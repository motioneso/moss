//! The owner's Main chat thread and its messages in Postgres (`app.chat_threads`,
//! `app.chat_messages`, `app.chat_module_notices`), written the way the old app writes them.
//!
//! Every function takes the client of an open data context, so the signed-in owner's row-level
//! security applies and each call joins the caller's transaction. Nothing here opens a
//! connection, commits or switches roles.
pub mod agents;
pub mod dispatches;
pub mod voice;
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

/// Stores the result of a chat mute request as its own assistant message, so the pill or the
/// choices survive a reload. `result` must already be validated; `body` is the plain-text
/// version the agent also sees in the history. It carries no turn id, because a turn id would
/// make the interrupted-turn repair think the turn's real reply was saved.
pub async fn insert_mute_result(
    db: &Client,
    thread: Uuid,
    body: &str,
    result: &Value,
) -> Result<Uuid, Error> {
    let tools = serde_json::json!({"selectedTools": [], "heartbeatMuteV1": result});
    insert_message(
        db,
        &NewMessage {
            id: Uuid::new_v4(),
            thread,
            role: Role::Assistant,
            status: Status::Stored,
            body,
            origin: None,
            tool_metadata: Some(&tools),
            created_at: None,
        },
    )
    .await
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
    insert_message(
        db,
        &NewMessage {
            id,
            thread,
            role: Role::Assistant,
            status: Status::Stored,
            body,
            origin,
            tool_metadata: None,
            created_at,
        },
    )
    .await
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
pub async fn insert_notice_receipt(
    db: &Client,
    notice: &Notice<'_>,
    thread: Uuid,
    message: Uuid,
) -> Result<Uuid, Error> {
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
pub async fn notify_arrival(
    db: &Client,
    channel: &str,
    owner: Uuid,
    thread: Uuid,
    message: Uuid,
) -> Result<(), Error> {
    let payload = serde_json::json!({"actorUserId": owner.to_string(), "threadId": thread.to_string(), "messageId": message.to_string()}).to_string();
    db.execute("SELECT pg_notify($1, $2)", &[&channel, &payload])
        .await?;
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
    pub failed: bool,
    pub attachments: Option<Value>,
    /// The saved result of a "stop telling me about X" request, when this message carries one.
    pub mute: Option<Value>,
    /// Saved completed steps for an assistant reply, when present.
    pub steps: Option<Value>,
    /// Saved settled background job card metadata, when present.
    pub job: Option<Value>,
    /// The turn id recorded in `tool_metadata->>'turnId'`, when present.
    pub turn_id: Option<String>,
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
    Ok(rows
        .iter()
        .map(|r| ThreadRow {
            id: r.get(0),
            title: r.get(1),
            is_main: r.get(2),
        })
        .collect())
}

/// The messages the drawer shows for one of the owner's threads, oldest first. Like the old
/// app, every message shows except the empty action outcomes it hides, so imported chats read
/// the same.
pub async fn messages(db: &Client, thread: Uuid) -> Result<Vec<StoredMessage>, Error> {
    let rows = db
        .query(
            "SELECT id, role::text, body, status <> 'stored', COALESCE(tool_metadata->'heartbeatMuteV1',
                     (SELECT e->'result' FROM jsonb_array_elements(CASE WHEN jsonb_typeof(tool_metadata->'activity') = 'array' THEN tool_metadata->'activity' ELSE '[]'::jsonb END) e
                       WHERE e->>'kind' = 'action_result' AND e->>'toolName' = 'chat.heartbeatMute' AND e->'result'->>'status' IN ('muted', 'choose') LIMIT 1)), tool_metadata->'attachments', tool_metadata->'steps', tool_metadata->>'turnId', tool_metadata->'job'
                FROM app.chat_messages
              WHERE thread_id = $1 AND owner_user_id = app.current_actor_user_id()
                AND NOT (role = 'user' AND status = 'pending' AND COALESCE(tool_metadata->'queued' = 'true'::jsonb, false))
                AND NOT COALESCE(tool_metadata->'queuedDismissed' = 'true'::jsonb, false)
                AND NOT COALESCE(body = '' AND role = 'assistant' AND status = 'stored' AND tool_metadata->'actionOutcomeOnly' = 'true'::jsonb AND tool_metadata->'actionOutcomeHidden' = 'true'::jsonb, false)
              ORDER BY created_at, CASE WHEN role = 'user' THEN 0 ELSE 1 END, id",
            &[&thread],
        )
        .await?;
    Ok(rows
        .iter()
        .map(|r| {
            let role: String = r.get(1);
            StoredMessage {
                id: r.get(0),
                role: if role == "user" {
                    Role::User
                } else {
                    Role::Assistant
                },
                body: r.get(2),
                failed: r.get(3),
                mute: r.get(4),
                attachments: r.get(5),
                steps: r.get(6),
                turn_id: r.get(7),
                job: r.get(8),
            }
        })
        .collect())
}

const ACTIVE_JOB_KEY_PREFIX: &str = "chat.active_job:";
const QUEUED_MSG_KEY_PREFIX: &str = "chat.queued_msg:";

fn active_job_key(thread: Uuid, turn_id: &str) -> String {
    format!("{ACTIVE_JOB_KEY_PREFIX}{thread}:{turn_id}")
}

fn queued_msg_key(message_id: Uuid) -> String {
    format!("{QUEUED_MSG_KEY_PREFIX}{message_id}")
}

fn escape_like_prefix(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

/// Records or updates the running background job marker in owner-scoped `app.preferences` so a
/// server restart can settle it as `Stopped: Moss restarted` without mutating `app.chat_messages`.
/// Skips incognito or unowned threads.
pub async fn record_running_job(
    db: &Client,
    thread: Uuid,
    turn_id: &str,
    job_meta: &Value,
) -> Result<(), Error> {
    if !owns_thread(db, thread).await? {
        return Ok(());
    }
    let key = active_job_key(thread, turn_id);
    db.execute(
        "INSERT INTO app.preferences (owner_user_id, key, value_json, updated_at)
         VALUES (app.current_actor_user_id(), $1, $2::jsonb, now())
         ON CONFLICT (owner_user_id, key)
         DO UPDATE SET value_json = EXCLUDED.value_json, updated_at = now()",
        &[&key, job_meta],
    )
    .await?;
    Ok(())
}

/// Clears the running background job marker once its turn settles.
pub async fn clear_running_job_marker(
    db: &Client,
    thread: Uuid,
    turn_id: &str,
) -> Result<(), Error> {
    let key = active_job_key(thread, turn_id);
    db.execute(
        "DELETE FROM app.preferences
          WHERE owner_user_id = app.current_actor_user_id()
            AND key = $1",
        &[&key],
    )
    .await?;
    Ok(())
}

/// Settles any background job left running by an earlier server boot (`bootId <> current_boot_id`)
/// that never stored an assistant reply, recording a `Stopped: Moss restarted` job card so it
/// never spins forever after a restart.
pub async fn reconcile_restarted_jobs(
    db: &Client,
    thread: Uuid,
    current_boot_id: &str,
) -> Result<usize, Error> {
    if !owns_thread(db, thread).await? {
        return Ok(0);
    }
    let prefix = format!("{ACTIVE_JOB_KEY_PREFIX}{thread}:");
    let pattern = format!("{}%", escape_like_prefix(&prefix));
    let rows = db
        .query(
            "SELECT key, value_json, updated_at
               FROM app.preferences
              WHERE owner_user_id = app.current_actor_user_id()
                AND key LIKE $1 ESCAPE '\\'
                AND value_json->>'state' = 'running'
                AND value_json->>'bootId' IS DISTINCT FROM $2
              ORDER BY updated_at, id",
            &[&pattern, &current_boot_id],
        )
        .await?;
    let mut settled = 0usize;
    for r in &rows {
        let key: String = r.get(0);
        let bg: Value = r.get(1);
        let at: DateTime<Utc> = r.get(2);
        let turn = bg["id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .or_else(|| key.strip_prefix(&prefix))
            .unwrap_or("")
            .to_owned();
        if !turn.is_empty() {
            let already_replied = db
                .query_opt(
                    "SELECT 1 FROM app.chat_messages
                      WHERE thread_id = $1
                        AND owner_user_id = app.current_actor_user_id()
                        AND role = 'assistant'
                        AND tool_metadata->>'turnId' = $2
                      LIMIT 1",
                    &[&thread, &turn],
                )
                .await?
                .is_some();
            if !already_replied {
                let title = bg["title"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("Background job");
                let steps_val = bg
                    .get("steps")
                    .cloned()
                    .filter(|v| v.is_array())
                    .unwrap_or_else(|| serde_json::json!([]));
                let steps_done = steps_val
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter(|s| s["status"].as_str() == Some("done"))
                            .count()
                    })
                    .unwrap_or(0);
                let started_unix = bg["startedAtUnix"].as_i64().unwrap_or(at.timestamp());
                let elapsed_secs = (Utc::now().timestamp() - started_unix).max(0) as u64;
                let job_card = serde_json::json!({
                    "id": turn,
                    "title": title,
                    "state": "stopped",
                    "status_text": "Stopped: Moss restarted",
                    "elapsed_secs": elapsed_secs,
                    "steps_done": steps_done,
                    "summary": "Stopped: Moss restarted.",
                    "steps": steps_val,
                });
                let tools = serde_json::json!({
                    "selectedTools": [],
                    "turnId": turn,
                    "interruptedTurn": true,
                    "steps": steps_val,
                    "job": job_card,
                });
                insert_message(
                    db,
                    &NewMessage {
                        id: Uuid::new_v4(),
                        thread,
                        role: Role::Assistant,
                        status: Status::Error,
                        body: "Stopped: Moss restarted.",
                        origin: None,
                        tool_metadata: Some(&tools),
                        created_at: None,
                    },
                )
                .await?;
                settled += 1;
            }
        }
        db.execute(
            "DELETE FROM app.preferences
              WHERE owner_user_id = app.current_actor_user_id()
                AND key = $1",
            &[&key],
        )
        .await?;
    }
    Ok(settled)
}

/// Inserts a follow-up user message queued to run after the active background job finishes.
/// The message text stays in owner-scoped Postgres (`app.preferences` under FORCE RLS); the job
/// queue carries only its UUID, and `app.chat_messages` is only written when the message runs.
pub async fn insert_queued_message(db: &Client, thread: Uuid, body: &str) -> Result<Uuid, Error> {
    let id = Uuid::new_v4();
    let key = queued_msg_key(id);
    let payload = serde_json::json!({
        "id": id.to_string(),
        "threadId": thread.to_string(),
        "body": body,
        "queuedAtMs": Utc::now().timestamp_millis(),
    });
    db.execute(
        "INSERT INTO app.preferences (owner_user_id, key, value_json, updated_at)
         VALUES (app.current_actor_user_id(), $1, $2::jsonb, now())",
        &[&key, &payload],
    )
    .await?;
    Ok(id)
}

/// Lists pending queued follow-up messages for `thread`, oldest first.
pub async fn list_queued_messages(db: &Client, thread: Uuid) -> Result<Vec<(Uuid, String)>, Error> {
    let pattern = format!("{}%", escape_like_prefix(QUEUED_MSG_KEY_PREFIX));
    let thread_str = thread.to_string();
    let rows = db
        .query(
            "SELECT value_json->>'id', value_json->>'body'
               FROM app.preferences
              WHERE owner_user_id = app.current_actor_user_id()
                AND key LIKE $1 ESCAPE '\\'
                AND value_json->>'threadId' = $2
              ORDER BY COALESCE((value_json->>'queuedAtMs')::bigint, 0), updated_at, id",
            &[&pattern, &thread_str],
        )
        .await?;
    Ok(rows
        .into_iter()
        .filter_map(|r| {
            let id_str: String = r.get(0);
            let body: String = r.get(1);
            Uuid::parse_str(&id_str).ok().map(|id| (id, body))
        })
        .collect())
}

/// Loads one pending queued message owned by the current actor.
pub async fn load_queued_message(
    db: &Client,
    message_id: Uuid,
) -> Result<Option<(Uuid, String)>, Error> {
    let key = queued_msg_key(message_id);
    let row = db
        .query_opt(
            "SELECT value_json->>'threadId', value_json->>'body'
               FROM app.preferences
              WHERE owner_user_id = app.current_actor_user_id()
                AND key = $1",
            &[&key],
        )
        .await?;
    Ok(row.and_then(|r| {
        let thread_str: String = r.get(0);
        let body: String = r.get(1);
        Uuid::parse_str(&thread_str).ok().map(|t| (t, body))
    }))
}

/// Atomically claims a pending queued message and inserts it as a stored user message for
/// `turn_id`. Using `DELETE ... RETURNING` guarantees at-most-once promotion across concurrent
/// workers without needing `UPDATE` on `app.chat_messages`.
pub async fn promote_queued_message(
    db: &Client,
    message_id: Uuid,
    turn_id: &str,
) -> Result<Option<(Uuid, String)>, Error> {
    let key = queued_msg_key(message_id);
    let row = db
        .query_opt(
            "DELETE FROM app.preferences
              WHERE owner_user_id = app.current_actor_user_id()
                AND key = $1
              RETURNING value_json->>'threadId', value_json->>'body'",
            &[&key],
        )
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let thread_str: String = row.get(0);
    let body: String = row.get(1);
    let Ok(thread) = Uuid::parse_str(&thread_str) else {
        return Ok(None);
    };
    let tools = serde_json::json!({"selectedTools": [], "turnId": turn_id});
    insert_message(
        db,
        &NewMessage {
            id: message_id,
            thread,
            role: Role::User,
            status: Status::Stored,
            body: &body,
            origin: None,
            tool_metadata: Some(&tools),
            created_at: None,
        },
    )
    .await?;
    Ok(Some((thread, body)))
}

/// Dismisses a pending queued message owned by the current actor.
pub async fn dismiss_queued_message(db: &Client, message_id: Uuid) -> Result<bool, Error> {
    let key = queued_msg_key(message_id);
    let n = db
        .execute(
            "DELETE FROM app.preferences
              WHERE owner_user_id = app.current_actor_user_id()
                AND key = $1",
            &[&key],
        )
        .await?;
    Ok(n > 0)
}

/// One turn the summary and the replay both count: a stored message, or the note an
/// interrupted reply left in its place.
pub struct CoverageTurn {
    pub id: Uuid,
    pub user: bool,
    pub body: String,
    /// Display metadata only, for fresh-session attachment replay. Meeting turns withhold it.
    pub attachments: Option<Value>,
}

/// Stands in for the text of a meeting-chat turn wherever saved history is handed on.
pub const WITHHELD: &str = "[withheld]";

impl CoverageTurn {
    /// A turn as read from storage. A meeting-chat turn keeps its place in the order and its
    /// token cost but its text never leaves the store.
    pub fn stored(id: Uuid, user: bool, body: String, meeting: bool) -> Self {
        Self {
            id,
            user,
            body: if meeting { WITHHELD.to_owned() } else { body },
            attachments: None,
        }
    }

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
        let summary = self
            .summary
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let at = self
            .frontier
            .and_then(|f| self.turns.iter().position(|t| t.id == f));
        match (summary, at) {
            (Some(s), Some(i)) if self.revision >= 1 => (Some(s), &self.turns[i + 1..]),
            _ => (None, &self.turns[..]),
        }
    }
}

/// Stores the interrupted-reply note for every saved question that never got a reply, as the old
/// app does for turns an earlier run left unfinished. The note sits right after its question
/// unless a summary already covers that spot, and then it is stamped with the present time.
/// Call it only when no turn of this conversation is running. Returns how many were stored.
pub async fn repair_interrupted(db: &Client, thread: Uuid) -> Result<usize, Error> {
    let rows = db
        .query(
            "SELECT m.tool_metadata->>'turnId', m.created_at,
                    coalesce(m.created_at <= (SELECT f.created_at FROM app.chat_messages f WHERE f.id = t.summary_covered_through_message_id), false)
               FROM app.chat_messages m
               JOIN app.chat_threads t ON t.id = m.thread_id
              WHERE m.thread_id = $1 AND m.owner_user_id = app.current_actor_user_id() AND NOT t.incognito
                AND m.role = 'user' AND m.status = 'stored' AND m.tool_metadata->>'turnId' IS NOT NULL
                AND NOT EXISTS (SELECT 1 FROM app.chat_messages a
                                 WHERE a.thread_id = m.thread_id AND a.role = 'assistant'
                                   AND a.tool_metadata->>'turnId' = m.tool_metadata->>'turnId')
              ORDER BY m.created_at, m.id",
            &[&thread],
        )
        .await?;
    for r in &rows {
        let turn: String = r.get(0);
        let covered: bool = r.get(2);
        let at: DateTime<Utc> = r.get(1);
        let tools =
            serde_json::json!({"selectedTools": [], "turnId": turn, "interruptedTurn": true});
        insert_message(
            db,
            &NewMessage {
                id: Uuid::new_v4(),
                thread,
                role: Role::Assistant,
                status: Status::Error,
                body: INTERRUPTED_REPLY_TEXT,
                origin: None,
                tool_metadata: Some(&tools),
                created_at: if covered { None } else { Some(at) },
            },
        )
        .await?;
    }
    Ok(rows.len())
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
            "SELECT id, role::text, body, tool_metadata ? 'meetingChatV1', tool_metadata->'attachments' FROM app.chat_messages
              WHERE thread_id = $1 AND owner_user_id = app.current_actor_user_id() AND role IN ('user','assistant')
                AND NOT COALESCE(tool_metadata->'queuedDismissed' = 'true'::jsonb, false)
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
        turns: rows
            .iter()
            .map(|r| {
                let meeting = r.get(3);
                let mut turn = CoverageTurn::stored(
                    r.get(0),
                    r.get::<_, String>(1) == "user",
                    r.get(2),
                    meeting,
                );
                if turn.user && !meeting {
                    turn.attachments = r.get(4);
                }
                turn
            })
            .collect(),
    }))
}

/// Whether the owner lets chats recall past conversations and saved facts. Both default on.
pub async fn memory_settings(db: &Client) -> Result<(bool, bool), Error> {
    let row = db
        .query_opt(
            "SELECT recall_enabled, facts_enabled FROM app.chat_user_memory_settings WHERE user_id = app.current_actor_user_id()",
            &[],
        )
        .await?;
    Ok(row.map_or((true, true), |r| (r.get(0), r.get(1))))
}

/// The memory block recalled for one message, and how many facts and passages it holds.
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Recall {
    pub text: String,
    pub count: usize,
    /// True when a recalled passage came from a conversation with no provenance record.
    pub unknown_history: bool,
}

/// One recalled passage from a past conversation, before ranking.
pub struct Candidate {
    pub text: String,
    pub date: String,
    pub similarity: f64,
    pub days_ago: f64,
    /// The conversation has no provenance record, so its history is unknown.
    pub unknown: bool,
}

/// The owner's closest past-conversation passages for a question vector. Passages from a
/// conversation known to hold outside content, or that look like they hold a credential, are never
/// returned. A conversation with no provenance record is returned and flagged `unknown`.
pub async fn recall_candidates(db: &Client, vector: &str) -> Result<Vec<Candidate>, Error> {
    let rows = db
        .query(
            "WITH zone AS (SELECT coalesce((SELECT p.value_json->>'timezone' FROM app.preferences p WHERE p.key='locale' AND jsonb_typeof(p.value_json->'timezone')='string' AND EXISTS(SELECT 1 FROM pg_timezone_names WHERE lower(name)=lower(p.value_json->>'timezone') AND name NOT LIKE 'posix/%' AND name NOT LIKE 'right/%')), 'America/Los_Angeles') AS tz)
             SELECT c.text, 1 - (c.embedding <=> $1::text::vector),
                    to_char(coalesce(t.last_active_at, t.updated_at) AT TIME ZONE zone.tz, 'YYYY-MM-DD'),
                    extract(epoch FROM now() - coalesce(t.last_active_at, t.updated_at))::float8 / 86400,
                    NOT EXISTS (SELECT 1 FROM app.chat_conversation_provenance cp WHERE cp.thread_id::text = c.source_path AND cp.owner_user_id = app.current_actor_user_id())
               FROM app.memory_chunks c
               CROSS JOIN zone
               LEFT JOIN app.chat_threads t ON t.id::text = c.source_path AND t.owner_user_id = app.current_actor_user_id()
              WHERE c.embedding IS NOT NULL AND c.owner_user_id = app.current_actor_user_id() AND c.source_kind = 'chat'
                AND NOT EXISTS (SELECT 1 FROM app.chat_conversation_provenance cp WHERE cp.thread_id::text = c.source_path AND cp.owner_user_id = app.current_actor_user_id() AND cp.tainted_at IS NOT NULL)
                AND c.text !~* $2
              ORDER BY c.embedding <=> $1::text::vector
              LIMIT 20",
            &[&vector, &SENSITIVE],
        )
        .await?;
    Ok(rows
        .iter()
        .map(|r| Candidate {
            text: r.get(0),
            similarity: r.get(1),
            date: r
                .get::<_, Option<String>>(2)
                .unwrap_or_else(|| "unknown".to_owned()),
            days_ago: r.get::<_, Option<f64>>(3).unwrap_or(365.0),
            unknown: r.get(4),
        })
        .collect())
}

/// The best passages as the old app picks them: 60% similarity plus 25% recency (halving about
/// every 14 days), the top seven, and no more than 4,000 characters in all. Returns date and text.
pub fn rank_candidates(candidates: Vec<Candidate>) -> Vec<(String, String)> {
    rank_flagged(candidates).0
}

/// As `rank_candidates`, and whether any kept passage came from a conversation of unknown history.
pub fn rank_flagged(mut candidates: Vec<Candidate>) -> (Vec<(String, String)>, bool) {
    let score = |c: &Candidate| 0.6 * c.similarity + 0.25 * (-0.05 * c.days_ago).exp();
    candidates.sort_by(|a, b| score(b).total_cmp(&score(a)));
    let mut kept = Vec::new();
    let mut chars = 0usize;
    let mut unknown = false;
    for c in candidates.into_iter().take(7) {
        let len = c.text.encode_utf16().count();
        if chars + len > 4000 {
            break;
        }
        chars += len;
        unknown |= c.unknown;
        kept.push((c.date, c.text));
    }
    (kept, unknown)
}

/// What the owner has asked Moss to remember, most important first.
pub async fn active_facts(db: &Client) -> Result<Vec<String>, Error> {
    let rows = db
        .query(
            "SELECT content FROM app.chat_memory_facts WHERE owner_user_id = app.current_actor_user_id() AND status = 'active' AND content !~* $1 ORDER BY importance DESC, created_at DESC",
            &[&SENSITIVE],
        )
        .await?;
    Ok(rows.iter().map(|r| r.get(0)).collect())
}

/// Names a conversation after its first question, as the old app does: the first sentence,
/// capped at 60 characters. A title that looks like a credential is not used.
pub async fn name_from_first_question(
    db: &Client,
    thread: Uuid,
    question: &str,
) -> Result<(), Error> {
    let first = question
        .split(['.', '!', '?', '\n'])
        .next()
        .unwrap_or(question);
    let cleaned = first.split_whitespace().collect::<Vec<_>>().join(" ");
    let capped: String = if cleaned.chars().count() > 60 {
        format!(
            "{}…",
            cleaned.chars().take(57).collect::<String>().trim_end()
        )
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

    fn state(
        summary: Option<&str>,
        frontier_at: Option<usize>,
        revision: i32,
        n: usize,
    ) -> SummaryState {
        let turns: Vec<CoverageTurn> = (0..n)
            .map(|i| CoverageTurn {
                id: Uuid::from_u128(i as u128 + 1),
                user: i % 2 == 0,
                body: format!("t{i}"),
                attachments: None,
            })
            .collect();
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
        assert_eq!(
            rest.iter().map(|t| t.body.as_str()).collect::<Vec<_>>(),
            ["t3", "t4", "t5"]
        );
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
    fn a_meeting_chat_turn_never_hands_over_its_text() {
        let t = CoverageTurn::stored(
            Uuid::nil(),
            true,
            "what Dana said in the board meeting".into(),
            true,
        );
        assert_eq!(t.body, WITHHELD);
        let plain = CoverageTurn::stored(Uuid::nil(), true, "hello".into(), false);
        assert_eq!(plain.body, "hello");
    }

    #[test]
    fn only_a_kept_passage_of_unknown_history_raises_the_flag() {
        let c = |t: &str, unknown: bool| Candidate {
            text: t.into(),
            date: "d".into(),
            similarity: 0.5,
            days_ago: 0.0,
            unknown,
        };
        assert!(!rank_flagged(vec![c("a", false), c("b", false)]).1);
        assert!(rank_flagged(vec![c("a", false), c("b", true)]).1);
        assert!(!rank_flagged(vec![]).1);
    }

    #[test]
    fn recalled_passages_rank_by_similarity_and_recency_within_the_old_limits() {
        let c = |t: &str, sim: f64, days: f64| Candidate {
            text: t.into(),
            date: "d".into(),
            similarity: sim,
            days_ago: days,
            unknown: false,
        };
        let ranked = rank_candidates(vec![
            c("old close", 0.9, 400.0),
            c("new close", 0.9, 0.0),
            c("new far", 0.2, 0.0),
        ]);
        assert_eq!(
            ranked.iter().map(|r| r.1.as_str()).collect::<Vec<_>>(),
            ["new close", "old close", "new far"]
        );
        let many: Vec<Candidate> = (0..12)
            .map(|i| c(&format!("p{i}"), 0.5, i as f64))
            .collect();
        assert_eq!(rank_candidates(many).len(), 7);
        let big = vec![
            c(&"a".repeat(3000), 0.9, 0.0),
            c(&"b".repeat(1500), 0.8, 0.0),
            c("c", 0.7, 0.0),
        ];
        assert_eq!(rank_candidates(big).len(), 1);
    }

    #[test]
    fn a_turn_costs_its_role_label_and_text() {
        let t = CoverageTurn {
            id: Uuid::nil(),
            user: true,
            body: "abcdefgh".into(),
            attachments: None,
        };
        assert_eq!(t.tokens(), ("user: ".len() + 8).div_ceil(4));
    }
}
