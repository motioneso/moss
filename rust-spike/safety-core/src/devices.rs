//! Approved devices: one browser for one person.
//!
//! Every change of an `app.approved_devices` row is in this file. The browser holds 32 random
//! bytes in the `moss.device` cookie and the row holds their SHA-256. The cookie, its hash and
//! sign-in ids never reach a reply or a log line.
//!
//! A request has Talk when its live browser sign-in and its device cookie match one approved row
//! of the signed-in person. Every other request has Look.

use axum::http::header::USER_AGENT;
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Duration, Utc};
use rand::Rng;
use serde_json::json;
use tokio_postgres::error::SqlState;
use uuid::Uuid;

use crate::access::AccessContext;
use crate::auth;
use crate::db::DataContext;
use crate::error::{json_reply, ApiError};
use crate::http::{log, Platform};

/// A request to approve needs a sign-in younger than this.
const FRESH_SECONDS: i64 = 10 * 60;
const CODE_SECONDS: i64 = 10 * 60;
const REQUESTS_PER_SIGN_IN: i64 = 5;
const NAME_LIMIT: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Look,
    Talk,
}

impl Level {
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Look => "look",
            Level::Talk => "talk",
        }
    }
}

/// Proof that a request came from an approved device. Only [`talker`] makes one.
#[derive(Debug, Clone, Copy)]
pub struct Talker {
    device_id: Uuid,
}

impl Talker {
    pub fn device_id(&self) -> Uuid {
        self.device_id
    }
}

#[derive(Debug)]
pub enum DeviceError {
    /// The request needs an approved device.
    NeedsApproval,
    Refused {
        status: u16,
        code: &'static str,
        message: &'static str,
    },
    Api(ApiError),
}

const fn refused(status: u16, code: &'static str, message: &'static str) -> DeviceError {
    DeviceError::Refused {
        status,
        code,
        message,
    }
}

const FRESH_SIGN_IN: DeviceError = refused(
    403,
    "fresh_sign_in_required",
    "Sign in again to ask for approval",
);
const TOO_MANY: DeviceError = refused(
    429,
    "sign_in_again",
    "Too many requests from this sign-in. Sign in again",
);
const WRONG_CODE: DeviceError = refused(
    409,
    "code_mismatch",
    "That code no longer matches a waiting device",
);
const NOT_FOUND: DeviceError = refused(404, "device_not_found", "No such device");

impl From<ApiError> for DeviceError {
    fn from(error: ApiError) -> Self {
        DeviceError::Api(error)
    }
}

impl From<tokio_postgres::Error> for DeviceError {
    fn from(error: tokio_postgres::Error) -> Self {
        DeviceError::Api(error.into())
    }
}

impl IntoResponse for DeviceError {
    fn into_response(self) -> Response {
        match self {
            DeviceError::NeedsApproval => json_reply(
                403,
                &json!({
                    "error": "Approve this device to do that",
                    "code": "device_approval_required",
                    "level": "look",
                }),
            ),
            DeviceError::Refused {
                status,
                code,
                message,
            } => json_reply(status, &json!({ "error": message, "code": code })),
            DeviceError::Api(error) => error.into_response(),
        }
    }
}

// ----- Names -----

/// A short device name from a user agent, such as "Firefox on Linux".
pub fn device_label(agent: Option<&str>) -> String {
    let Some(agent) = agent.filter(|a| !a.trim().is_empty()) else {
        return "Unknown device".into();
    };
    if agent.contains("Tauri") || agent.contains("Moss") {
        return "Desktop app".into();
    }
    let browser = [
        ("Edg/", "Edge"),
        ("Firefox/", "Firefox"),
        ("Chrome/", "Chrome"),
        ("Safari/", "Safari"),
    ]
    .iter()
    .find(|(mark, _)| agent.contains(mark))
    .map(|(_, name)| *name);
    let system = [
        ("Android", "Android"),
        ("iPhone", "iPhone"),
        ("iPad", "iPad"),
        ("Windows", "Windows"),
        ("Mac OS X", "macOS"),
        ("Linux", "Linux"),
    ]
    .iter()
    .find(|(mark, _)| agent.contains(mark))
    .map(|(_, name)| *name);
    match (browser, system) {
        (Some(b), Some(s)) => format!("{b} on {s}"),
        (Some(b), None) => b.into(),
        (None, Some(s)) => s.into(),
        (None, None) => "Unknown device".into(),
    }
}

/// The name and kind a new row starts with. Both are for display only.
fn describe(headers: &HeaderMap) -> (String, &'static str) {
    let agent = headers.get(USER_AGENT).and_then(|v| v.to_str().ok());
    match agent {
        Some(a) if a.contains("MossAndroid/") => ("Android app".into(), "phone_app"),
        Some(a) if a.contains("Tauri") || a.contains("Moss") => {
            (device_label(agent), "desktop_app")
        }
        _ => (device_label(agent), "browser"),
    }
}

// ----- Level -----

async fn open(platform: &Platform, actor: Uuid) -> Result<DataContext, ApiError> {
    let access = AccessContext::new(actor, format!("devices:{}", Uuid::new_v4()));
    DataContext::open(&platform.app, &access).await
}

/// The approved row this request's cookie and sign-in both match.
async fn matching_device(
    platform: &Platform,
    headers: &HeaderMap,
    actor: Uuid,
) -> Result<Option<Uuid>, ApiError> {
    let Some(token_hash) = platform.sessions.device_hash(headers) else {
        return Ok(None);
    };
    let Some(session) = auth::browser_session_id(platform, headers, actor).await? else {
        return Ok(None);
    };
    let cx = open(platform, actor).await?;
    let row = cx
        .db()
        .query_opt(
            "SELECT id, COALESCE(last_seen_at < now() - interval '1 minute', true) \
               FROM app.approved_devices \
              WHERE owner_user_id = $1 AND token_hash = $2 AND session_id = $3 \
                AND state = 'approved'",
            &[&actor, &token_hash, &session],
        )
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let (id, stale): (Uuid, bool) = (row.get(0), row.get(1));
    if stale {
        cx.db()
            .execute(
                "UPDATE app.approved_devices SET last_seen_at = now() \
                  WHERE id = $1 AND state = 'approved'",
                &[&id],
            )
            .await?;
        cx.commit().await?;
    }
    Ok(Some(id))
}

/// What this request may do. Anything that sends on a person's behalf asks here.
pub async fn device_level(
    platform: &Platform,
    headers: &HeaderMap,
    actor: Uuid,
) -> Result<Level, ApiError> {
    Ok(match matching_device(platform, headers, actor).await? {
        Some(_) => Level::Talk,
        None => Level::Look,
    })
}

/// The gate for a write that needs Talk. A failed check refuses the write.
pub async fn talker(
    platform: &Platform,
    headers: &HeaderMap,
    actor: Uuid,
) -> Result<Talker, DeviceError> {
    match matching_device(platform, headers, actor).await {
        Ok(Some(device_id)) => Ok(Talker { device_id }),
        Ok(None) => Err(DeviceError::NeedsApproval),
        Err(error) => {
            let (_, body) = error.status_and_body();
            log(json!({ "level": "error", "event": "devices.check_failed", "reply": body }));
            Err(refused(
                503,
                "device_check_unavailable",
                "Could not check this device. Nothing was changed",
            ))
        }
    }
}

// ----- The owner's action list -----

async fn record(
    cx: &DataContext,
    action: &str,
    target: Uuid,
    device: Option<Uuid>,
) -> Result<(), ApiError> {
    // The chat module owns the log, and this function is its entry point.
    cx.db()
        .execute(
            "SELECT app.record_agent_action($1, 'device', $2, $3)",
            &[&action, &target.to_string(), &device],
        )
        .await?;
    Ok(())
}

// ----- Sign-up and sign-in -----

/// Approves the browser that just created an account.
pub(crate) async fn on_sign_up(
    platform: &Platform,
    headers: &HeaderMap,
    cookie: &str,
    user: Uuid,
    session: Uuid,
) {
    let written = async {
        let cx = open(platform, user).await?;
        let (label, kind) = describe(headers);
        let row = cx
            .db()
            .query_one(
                "INSERT INTO app.approved_devices \
                   (owner_user_id, label, device_kind, token_hash, session_id, state, \
                    approved_via, approved_at, last_seen_at) \
                 VALUES ($1, $2, $3, $4, $5, 'approved', 'bootstrap', now(), now()) \
                 RETURNING id",
                &[&user, &label, &kind, &auth::hash_device(cookie), &session],
            )
            .await?;
        let id: Uuid = row.get(0);
        record(&cx, "device_approve", id, Some(id)).await?;
        cx.commit().await
    }
    .await;
    warn_if_failed("sign_up", written);
}

/// Ties this browser's approval to its new sign-in and cancels its waiting request.
pub(crate) async fn on_sign_in(platform: &Platform, cookie: &str, user: Uuid, session: Uuid) {
    let written = async {
        let cx = open(platform, user).await?;
        let token_hash = auth::hash_device(cookie);
        cx.db()
            .execute(
                "UPDATE app.approved_devices SET session_id = $3, last_seen_at = now() \
                  WHERE owner_user_id = $1 AND token_hash = $2 AND state = 'approved'",
                &[&user, &token_hash, &session],
            )
            .await?;
        revoke_waiting(&cx, &token_hash).await?;
        cx.commit().await
    }
    .await;
    warn_if_failed("sign_in", written);
}

/// A device write never fails a sign-in. The browser keeps Look.
fn warn_if_failed(step: &str, written: Result<(), ApiError>) {
    let Err(error) = written else { return };
    // The detail is the database's code and message, which carry no row values.
    let detail = match error {
        ApiError::Internal(detail) => detail,
        _ => String::new(),
    };
    log(json!({
        "level": "warn", "event": "devices.write_failed", "step": step, "detail": detail
    }));
}

/// Revokes the actor's waiting requests from one browser.
async fn revoke_waiting(cx: &DataContext, token_hash: &[u8]) -> Result<(), ApiError> {
    cx.db()
        .execute(
            "UPDATE app.approved_devices \
                SET state = 'revoked', code = NULL, expires_at = NULL, revoked_at = now() \
              WHERE owner_user_id = $1 AND token_hash = $2 AND state = 'pending'",
            &[&cx.actor_user_id(), &token_hash],
        )
        .await?;
    Ok(())
}

// ----- Asking -----

/// A request that passed its checks and has not been written.
pub struct RequestPlan {
    actor: Uuid,
    session: Uuid,
    token_hash: Vec<u8>,
    label: String,
    kind: &'static str,
    /// The account had never used its one first-device approval.
    first: bool,
}

/// How an approval request ended.
#[derive(Debug)]
pub struct Requested {
    pub id: Uuid,
    /// Empty when the browser is approved.
    pub code: Option<String>,
    pub expires_at: Option<DateTime<Utc>>,
    /// The name of a device this request approved for the first time.
    pub newly_approved: Option<String>,
}

/// The checks a request passes before anything is written.
pub async fn plan_request(
    platform: &Platform,
    headers: &HeaderMap,
    actor: Uuid,
) -> Result<RequestPlan, DeviceError> {
    let session = auth::browser_session(platform, headers, actor).await?;
    let Some((session, signed_in_at)) = session else {
        return Err(FRESH_SIGN_IN);
    };
    if Utc::now() - signed_in_at >= Duration::seconds(FRESH_SECONDS) {
        return Err(FRESH_SIGN_IN);
    }
    // Sign-in sets the cookie, so a fresh sign-in always carries one.
    let Some(token_hash) = platform.sessions.device_hash(headers) else {
        return Err(FRESH_SIGN_IN);
    };
    let cx = open(platform, actor).await?;
    let first: bool = cx
        .db()
        .query_one(
            "SELECT NOT EXISTS (SELECT 1 FROM app.approved_devices \
              WHERE owner_user_id = $1 AND approved_via = 'bootstrap')",
            &[&actor],
        )
        .await?
        .get(0);
    let (label, kind) = describe(headers);
    Ok(RequestPlan {
        actor,
        session,
        token_hash,
        label,
        kind,
        first,
    })
}

/// Writes the request. The account's first browser is approved at once.
pub async fn apply_request(
    platform: &Platform,
    plan: RequestPlan,
) -> Result<Requested, DeviceError> {
    let cx = open(platform, plan.actor).await?;
    // One request at a time for each account, so the count below holds.
    cx.db()
        .execute(
            "SELECT pg_advisory_xact_lock(hashtextextended('approved_devices:' || $1, 0))",
            &[&plan.actor.to_string()],
        )
        .await?;

    let approved = cx
        .db()
        .query_opt(
            "UPDATE app.approved_devices SET session_id = $3, last_seen_at = now() \
              WHERE owner_user_id = $1 AND token_hash = $2 AND state = 'approved' RETURNING id",
            &[&plan.actor, &plan.token_hash, &plan.session],
        )
        .await?;
    if let Some(row) = approved {
        cx.commit().await?;
        return Ok(Requested {
            id: row.get(0),
            code: None,
            expires_at: None,
            newly_approved: None,
        });
    }

    let used: i64 = cx
        .db()
        .query_one(
            "SELECT count(*) FROM app.approved_devices \
              WHERE owner_user_id = $1 AND session_id = $2",
            &[&plan.actor, &plan.session],
        )
        .await?
        .get(0);
    if used >= REQUESTS_PER_SIGN_IN {
        return Err(TOO_MANY);
    }

    revoke_waiting(&cx, &plan.token_hash).await?;
    // Lapsed requests give their codes back.
    cx.db()
        .execute(
            "UPDATE app.approved_devices \
                SET state = 'revoked', code = NULL, expires_at = NULL, revoked_at = now() \
              WHERE owner_user_id = $1 AND state = 'pending' AND expires_at <= now()",
            &[&plan.actor],
        )
        .await?;

    if plan.first {
        if let Some(id) = insert_first(&cx, &plan).await? {
            record(&cx, "device_approve", id, Some(id)).await?;
            cx.commit().await?;
            return Ok(Requested {
                id,
                code: None,
                expires_at: None,
                newly_approved: Some(plan.label),
            });
        }
    }

    let expires_at = Utc::now() + Duration::seconds(CODE_SECONDS);
    for _ in 0..20 {
        let code = format!("{:06}", rand::thread_rng().gen_range(0..1_000_000));
        cx.db().batch_execute("SAVEPOINT device_code").await?;
        let row = cx
            .db()
            .query_one(
                "INSERT INTO app.approved_devices \
                   (owner_user_id, label, device_kind, token_hash, session_id, state, code, \
                    expires_at) \
                 VALUES ($1, $2, $3, $4, $5, 'pending', $6, $7) RETURNING id",
                &[
                    &plan.actor,
                    &plan.label,
                    &plan.kind,
                    &plan.token_hash,
                    &plan.session,
                    &code,
                    &expires_at,
                ],
            )
            .await;
        match row {
            Ok(row) => {
                cx.commit().await?;
                return Ok(Requested {
                    id: row.get(0),
                    code: Some(code),
                    expires_at: Some(expires_at),
                    newly_approved: None,
                });
            }
            Err(error) if violates(&error, "approved_devices_pending_code") => {
                cx.db()
                    .batch_execute("ROLLBACK TO SAVEPOINT device_code")
                    .await?;
            }
            Err(error) => return Err(error.into()),
        }
    }
    Err(ApiError::Internal("no free device code".into()).into())
}

/// The first-device row, or nothing when another browser took that place meanwhile.
async fn insert_first(cx: &DataContext, plan: &RequestPlan) -> Result<Option<Uuid>, ApiError> {
    cx.db().batch_execute("SAVEPOINT first_device").await?;
    let row = cx
        .db()
        .query_one(
            "INSERT INTO app.approved_devices \
               (owner_user_id, label, device_kind, token_hash, session_id, state, approved_via, \
                approved_at, last_seen_at) \
             VALUES ($1, $2, $3, $4, $5, 'approved', 'bootstrap', now(), now()) RETURNING id",
            &[
                &plan.actor,
                &plan.label,
                &plan.kind,
                &plan.token_hash,
                &plan.session,
            ],
        )
        .await;
    match row {
        Ok(row) => Ok(Some(row.get(0))),
        Err(error) if violates(&error, "approved_devices_one_bootstrap") => {
            cx.db()
                .batch_execute("ROLLBACK TO SAVEPOINT first_device")
                .await?;
            Ok(None)
        }
        Err(error) => Err(error.into()),
    }
}

fn violates(error: &tokio_postgres::Error, constraint: &str) -> bool {
    error.code() == Some(&SqlState::UNIQUE_VIOLATION)
        && error.as_db_error().and_then(|db| db.constraint()) == Some(constraint)
}

/// Withdraws this browser's own waiting request.
pub async fn cancel_request(
    platform: &Platform,
    headers: &HeaderMap,
    actor: Uuid,
) -> Result<(), DeviceError> {
    let Some(token_hash) = platform.sessions.device_hash(headers) else {
        return Ok(());
    };
    let cx = open(platform, actor).await?;
    revoke_waiting(&cx, &token_hash).await?;
    cx.commit().await?;
    Ok(())
}

// ----- Deciding, renaming, removing -----

/// Approves a waiting request that still has the code the person compared. It returns the
/// approved device's name.
pub async fn approve(
    platform: &Platform,
    talker: Talker,
    actor: Uuid,
    id: Uuid,
    code: &str,
) -> Result<String, DeviceError> {
    let cx = open(platform, actor).await?;
    let changed = cx
        .db()
        .query_opt(
            "UPDATE app.approved_devices \
                SET state = 'approved', code = NULL, expires_at = NULL, approved_at = now(), \
                    approved_via = 'approved_device', approved_by_device_id = $4 \
              WHERE id = $1 AND owner_user_id = $2 AND state = 'pending' \
                AND code = $3 AND expires_at > now() \
                AND EXISTS (SELECT 1 FROM app.approved_devices approver \
                             WHERE approver.id = $4 AND approver.state = 'approved' FOR SHARE) \
              RETURNING label",
            &[&id, &actor, &code, &talker.device_id],
        )
        .await?;
    let Some(row) = changed else {
        return Err(WRONG_CODE);
    };
    record(&cx, "device_approve", id, Some(talker.device_id)).await?;
    cx.commit().await?;
    Ok(row.get(0))
}

/// Turns a waiting request down.
pub async fn deny(
    platform: &Platform,
    talker: Talker,
    actor: Uuid,
    id: Uuid,
) -> Result<(), DeviceError> {
    let cx = open(platform, actor).await?;
    let changed = cx
        .db()
        .execute(
            "UPDATE app.approved_devices \
                SET state = 'revoked', code = NULL, expires_at = NULL, revoked_at = now() \
              WHERE id = $1 AND owner_user_id = $2 AND state = 'pending'",
            &[&id, &actor],
        )
        .await?;
    if changed == 0 {
        return Err(NOT_FOUND);
    }
    record(&cx, "device_deny", id, Some(talker.device_id)).await?;
    cx.commit().await?;
    Ok(())
}

pub async fn rename(
    platform: &Platform,
    talker: Talker,
    actor: Uuid,
    id: Uuid,
    label: &str,
) -> Result<(), DeviceError> {
    let label = label.trim();
    let length = label.chars().count();
    if length == 0 || length > NAME_LIMIT || label.chars().any(char::is_control) {
        return Err(refused(
            400,
            "invalid_name",
            "A device name has 1 to 64 characters",
        ));
    }
    let cx = open(platform, actor).await?;
    let changed = cx
        .db()
        .execute(
            "UPDATE app.approved_devices SET label = $3 \
              WHERE id = $1 AND owner_user_id = $2 AND state = 'approved'",
            &[&id, &actor, &label],
        )
        .await?;
    if changed == 0 {
        return Err(NOT_FOUND);
    }
    record(&cx, "device_rename", id, Some(talker.device_id)).await?;
    cx.commit().await?;
    Ok(())
}

/// Takes the approval away, then signs that browser out. The order leaves the device without
/// Talk even when the second step fails.
pub async fn remove(
    platform: &Platform,
    talker: Talker,
    actor: Uuid,
    id: Uuid,
) -> Result<(), DeviceError> {
    let cx = open(platform, actor).await?;
    let row = cx
        .db()
        .query_opt(
            "UPDATE app.approved_devices SET state = 'revoked', revoked_at = now() \
              WHERE id = $1 AND owner_user_id = $2 AND state = 'approved' RETURNING session_id",
            &[&id, &actor],
        )
        .await?;
    let Some(row) = row else {
        return Err(NOT_FOUND);
    };
    let session: Uuid = row.get(0);
    record(&cx, "device_remove", id, Some(talker.device_id)).await?;
    cx.commit().await?;
    if auth::end_session(&platform.auth, actor, session)
        .await
        .is_err()
    {
        return Err(refused(
            503,
            "sign_out_failed",
            "The device was removed but is still signed in. Sign it out from Profile",
        ));
    }
    Ok(())
}

/// The server command's approval, for an account with no approved device left. It returns the
/// account and the device's name, or nothing when no account or waiting request matches.
pub async fn approve_by_server_command(
    platform: &Platform,
    email: &str,
    code: &str,
) -> Result<Option<(Uuid, String)>, ApiError> {
    let Some(user) = auth::user_id_by_email(&platform.auth, email).await? else {
        return Ok(None);
    };
    let cx = open(platform, user).await?;
    let row = cx
        .db()
        .query_opt(
            "UPDATE app.approved_devices \
                SET state = 'approved', code = NULL, expires_at = NULL, approved_at = now(), \
                    approved_via = 'server_command' \
              WHERE owner_user_id = $1 AND state = 'pending' AND code = $2 \
                AND expires_at > now() \
              RETURNING id, label",
            &[&user, &code],
        )
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    record(&cx, "device_approve", row.get(0), None).await?;
    cx.commit().await?;
    Ok(Some((user, row.get(1))))
}

// ----- Lists -----

/// One row of the owner's own list.
pub struct DeviceView {
    pub id: Uuid,
    pub label: String,
    pub kind: String,
    pub state: String,
    pub code: Option<String>,
    pub expires_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub approved_at: Option<DateTime<Utc>>,
    pub last_seen_at: Option<DateTime<Utc>>,
    /// The row belongs to the browser that asked.
    pub current: bool,
}

/// The actor's approved devices and waiting requests, with this browser's level. A Look browser
/// sees no other browser's request, so it cannot copy that code.
pub async fn list(
    platform: &Platform,
    headers: &HeaderMap,
    actor: Uuid,
) -> Result<(Level, Vec<DeviceView>), ApiError> {
    let level = device_level(platform, headers, actor).await?;
    let token_hash = platform.sessions.device_hash(headers);
    let all_waiting = level == Level::Talk;
    let cx = open(platform, actor).await?;
    let rows = cx
        .db()
        .query(
            "SELECT id, label, device_kind, state, code, expires_at, created_at, approved_at, \
                    last_seen_at, COALESCE(token_hash = $2, false) \
               FROM app.approved_devices \
              WHERE owner_user_id = $1 \
                AND (state = 'approved' \
                     OR (state = 'pending' AND expires_at > now() \
                         AND ($3 OR token_hash = $2))) \
              ORDER BY created_at, id",
            &[&actor, &token_hash, &all_waiting],
        )
        .await?;
    let devices = rows
        .iter()
        .map(|row| DeviceView {
            id: row.get(0),
            label: row.get(1),
            kind: row.get(2),
            state: row.get(3),
            code: row.get(4),
            expires_at: row.get(5),
            created_at: row.get(6),
            approved_at: row.get(7),
            last_seen_at: row.get(8),
            current: row.get(9),
        })
        .collect();
    Ok((level, devices))
}

/// One row of the admin's list, which carries no id.
pub struct EveryoneDevice {
    pub owner_name: String,
    pub label: String,
    pub kind: String,
    pub last_seen_at: Option<DateTime<Utc>>,
}

/// Every person's approved devices. The database answers nothing unless the actor is an admin.
pub async fn everyone(platform: &Platform, actor: Uuid) -> Result<Vec<EveryoneDevice>, ApiError> {
    let cx = open(platform, actor).await?;
    let rows = cx
        .db()
        .query(
            "SELECT owner_name, label, device_kind, last_seen_at \
               FROM app.list_approved_devices_for_admin()",
            &[],
        )
        .await?;
    Ok(rows
        .iter()
        .map(|row| EveryoneDevice {
            owner_name: row.get(0),
            label: row.get(1),
            kind: row.get(2),
            last_seen_at: row.get(3),
        })
        .collect())
}
