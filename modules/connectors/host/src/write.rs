//! Writes to the signed-in person's own mail and calendar: drafts, sends and calendar changes.
//! Every resource runs under the person's row-level security, so another person's account is
//! unreachable. A write is sent once and never retried, because a repeated send would send
//! twice. Answers carry a status and a cleaned reason only. Mail text, tokens and Google error
//! bodies never reach an answer or a log.
use crate::google::{self, GoogleConfig, RefreshFailure};
use crate::google_sync::{list_url, reason_of, urlencode, Failure};
use crate::imap::MailConfig;
use crate::imap_sync::{login, open};
use crate::mail_probe::{is_tls_error, smtp_transport};
use crate::store;
use anyhow::{anyhow, bail, Result};
use futures_util::TryStreamExt;
use lettre::{address::Envelope, AsyncTransport};
use moss_module_host::runtime::Request;
use portability::secrets::JsonSecretCipher;
use reqwest::Method;
use safety_core::db::DataContext;
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use uuid::Uuid;

/// A write must finish inside the five seconds the host gives a package call.
const BUDGET: Duration = Duration::from_millis(4000);
/// Gmail's documented maximum message size (25 MB).
const MIME_MAX: usize = 25 * 1024 * 1024;

pub async fn run(
    cx: &DataContext,
    cipher: &JsonSecretCipher,
    google: &GoogleConfig,
    mail: &MailConfig,
    request: &Request,
) -> Result<Value> {
    let p = &request.parameters;
    let id =
        Uuid::parse_str(store::text(p, "accountId")?).map_err(|_| anyhow!("Invalid account"))?;
    let deadline = Instant::now() + BUDGET;
    match request.resource.as_str() {
        "connectors.write-imap-send" | "connectors.write-imap-draft" => {
            imap(cx, cipher, mail, id, request, deadline).await
        }
        _ => {
            if !active_google(cx, id).await? {
                return Ok(json!({"result":"inactive"}));
            }
            let answer = match request.resource.as_str() {
                "connectors.write-gmail-draft" => {
                    gmail(cx, cipher, google, p, true, deadline).await?
                }
                "connectors.write-gmail-send" => {
                    gmail(cx, cipher, google, p, false, deadline).await?
                }
                "connectors.write-gmail-batch-modify" => {
                    gmail_batch_modify(cx, cipher, google, p, deadline).await?
                }
                "connectors.write-gmail-trash" => {
                    gmail_trash(cx, cipher, google, p, deadline).await?
                }
                "connectors.write-gmail-labels-list" => {
                    gmail_labels_list(cx, cipher, google, deadline).await?
                }
                "connectors.write-gmail-label-create" => {
                    gmail_label_create(cx, cipher, google, p, deadline).await?
                }
                "connectors.write-gmail-profile" => {
                    gmail_profile(cx, cipher, google, deadline).await?
                }
                "connectors.write-gmail-get-raw" => {
                    gmail_get_raw(cx, cipher, google, p, deadline).await?
                }
                "connectors.write-calendar-freebusy" => {
                    freebusy(cx, cipher, google, p, deadline).await?
                }
                "connectors.write-calendar-insert" => {
                    insert(cx, cipher, google, p, deadline).await?
                }
                "connectors.write-calendar-patch" => patch(cx, cipher, google, p, deadline).await?,
                "connectors.write-calendar-delete" => {
                    delete(cx, cipher, google, p, deadline).await?
                }
                _ => bail!("Unknown connectors resource"),
            };
            Ok(answer.unwrap_or_else(|failure| failure.answer()))
        }
    }
}

/// Row-level security keeps every other person's accounts out of this query.
async fn active_google(cx: &DataContext, id: Uuid) -> Result<bool> {
    Ok(cx
        .db()
        .query_opt(
            "SELECT 1 FROM app.connector_accounts WHERE id = $1 AND status = 'active' AND provider_id = 'google'",
            &[&id],
        )
        .await?
        .is_some())
}

struct Reply {
    status: u16,
    body: Value,
}

type Sent = std::result::Result<Reply, Failure>;
type Answer = std::result::Result<Value, Failure>;

struct GoogleWrite {
    method: Method,
    url: url::Url,
    body: Option<Value>,
    operation: &'static str,
}

/// One Google write, refreshed once on a 401 and never retried otherwise. Any HTTP answer comes
/// back as a reply, so the caller decides which statuses count.
async fn write(
    cx: &DataContext,
    cipher: &JsonSecretCipher,
    config: &GoogleConfig,
    request: GoogleWrite,
    deadline: Instant,
) -> Result<Sent> {
    let GoogleWrite {
        method,
        url,
        body,
        operation,
    } = request;
    let fail = |status, reason, sign_in| {
        Err(Failure {
            status,
            reason,
            operation,
            sign_in,
        })
    };
    let mut token = match google::fresh_access_token(cx, cipher, config, false).await? {
        Ok(token) => token,
        Err(RefreshFailure::NeedsSignIn) => return Ok(fail(None, None, true)),
        Err(_) => return Ok(fail(None, None, false)),
    };
    let mut refreshed = false;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(fail(None, Some("timeout".into()), false));
        }
        let sent = config.request(method.clone(), url.clone(), &token, body.clone(), left);
        let Ok(Ok((status, raw))) = tokio::time::timeout(left, sent).await else {
            return Ok(fail(None, Some("timeout".into()), false));
        };
        if status == 401 && !refreshed {
            refreshed = true;
            match google::fresh_access_token(cx, cipher, config, true).await? {
                Ok(next) => {
                    token = next;
                    continue;
                }
                Err(RefreshFailure::NeedsSignIn) => return Ok(fail(Some(401), None, true)),
                Err(_) => return Ok(fail(Some(401), None, false)),
            }
        }
        if status == 401 {
            return Ok(fail(Some(401), reason_of(&raw), true));
        }
        if !(200..300).contains(&status) {
            let reason = reason_of(&raw);
            return Ok(Ok(Reply {
                status,
                body: json!({"reason":reason}),
            }));
        }
        return Ok(Ok(Reply {
            status,
            body: serde_json::from_slice(&raw).unwrap_or(Value::Null),
        }));
    }
}

/// A refused write as a failure answer that holds only the status and a cleaned reason.
fn refused(reply: &Reply, operation: &'static str) -> Failure {
    Failure {
        status: Some(reply.status),
        reason: reply.body["reason"].as_str().map(String::from),
        operation,
        sign_in: false,
    }
}

fn calendar_url(
    config: &GoogleConfig,
    calendar: &str,
    tail: &str,
    send_updates: Option<&str>,
) -> Result<url::Url> {
    let mut query = Vec::new();
    if let Some(updates) = send_updates.filter(|u| matches!(*u, "all" | "externalOnly" | "none")) {
        query.push(("sendUpdates", updates));
    }
    list_url(
        config.calendar_base(),
        &format!("calendars/{}{tail}", urlencode(calendar)),
        &query,
    )
}

fn calendar_id(p: &Value) -> &str {
    p["calendarId"]
        .as_str()
        .filter(|c| !c.is_empty())
        .unwrap_or("primary")
}

fn mime(p: &Value) -> Result<&str> {
    let text = store::text(p, "mime")?;
    if text.len() > MIME_MAX {
        bail!("The message is too large");
    }
    Ok(text)
}

async fn gmail(
    cx: &DataContext,
    cipher: &JsonSecretCipher,
    config: &GoogleConfig,
    p: &Value,
    draft: bool,
    deadline: Instant,
) -> Result<Answer> {
    use base64::Engine;
    let raw = if let Some(encoded) = p["mimeBase64"].as_str().filter(|s| !s.is_empty()) {
        let decoded = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(encoded.trim_end_matches('='))
            .map_err(|_| anyhow!("Invalid mimeBase64"))?;
        if decoded.len() > MIME_MAX {
            bail!("The message is too large");
        }
        encoded.trim_end_matches('=').to_string()
    } else {
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(mime(p)?)
    };
    let mut message = json!({"raw":raw});
    // Gmail only threads a reply when the thread id is sent with it.
    if let Some(thread) = p["threadId"].as_str().filter(|t| !t.is_empty()) {
        message["threadId"] = json!(thread);
    }
    let (tail, body, operation) = if draft {
        ("drafts", json!({"message":message}), "gmail-draft")
    } else {
        ("messages/send", message, "gmail-send")
    };
    let url = list_url(config.gmail_base(), &format!("users/me/{tail}"), &[])?;
    let sent = write(
        cx,
        cipher,
        config,
        GoogleWrite {
            method: Method::POST,
            url,
            body: Some(body),
            operation,
        },
        deadline,
    )
    .await?;
    Ok(sent.and_then(|r| {
        if !(200..300).contains(&r.status) {
            return Err(refused(&r, operation));
        }
        let message = if draft { &r.body["message"] } else { &r.body };
        Ok(json!({"result":"ok","id":r.body["id"],"messageId":message["id"],"threadId":message["threadId"]}))
    }))
}

const GMAIL_BATCH_MAX: usize = 50;
const GMAIL_TRASH_MAX: usize = 10;
const GMAIL_LABEL_NAME_MAX: usize = 200;

fn gmail_string_list(p: &Value, key: &str) -> Vec<String> {
    p[key]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::trim))
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

fn batch_modify_body(p: &Value) -> Result<Value> {
    let ids = gmail_string_list(p, "ids");
    if ids.is_empty() || ids.len() > GMAIL_BATCH_MAX {
        bail!("Between 1 and {GMAIL_BATCH_MAX} message ids are required");
    }
    let add = gmail_string_list(p, "addLabelIds");
    let remove = gmail_string_list(p, "removeLabelIds");
    if add.is_empty() && remove.is_empty() {
        bail!("At least one label change is required");
    }
    let mut body = serde_json::Map::new();
    body.insert("ids".into(), json!(ids));
    if !add.is_empty() {
        body.insert("addLabelIds".into(), json!(add));
    }
    if !remove.is_empty() {
        body.insert("removeLabelIds".into(), json!(remove));
    }
    Ok(Value::Object(body))
}

async fn gmail_batch_modify(
    cx: &DataContext,
    cipher: &JsonSecretCipher,
    config: &GoogleConfig,
    p: &Value,
    deadline: Instant,
) -> Result<Answer> {
    let body = batch_modify_body(p)?;
    let url = list_url(config.gmail_base(), "users/me/messages/batchModify", &[])?;
    let sent = write(
        cx,
        cipher,
        config,
        GoogleWrite {
            method: Method::POST,
            url,
            body: Some(body),
            operation: "gmail-batch-modify",
        },
        deadline,
    )
    .await?;
    Ok(sent.and_then(|r| {
        if !(200..300).contains(&r.status) {
            return Err(refused(&r, "gmail-batch-modify"));
        }
        Ok(json!({"result":"ok"}))
    }))
}

/// Moves messages to Gmail Trash one call per id. Never calls permanent delete.
/// If a later call fails or times out after some messages were already trashed, returns
/// `result: "partial"` with the already-trashed ids so the caller never reports a false failure.
async fn gmail_trash(
    cx: &DataContext,
    cipher: &JsonSecretCipher,
    config: &GoogleConfig,
    p: &Value,
    deadline: Instant,
) -> Result<Answer> {
    let ids = gmail_string_list(p, "ids");
    if ids.is_empty() || ids.len() > GMAIL_TRASH_MAX {
        bail!("Between 1 and {GMAIL_TRASH_MAX} message ids are required");
    }
    let mut trashed = Vec::with_capacity(ids.len());
    for id in &ids {
        let url = list_url(
            config.gmail_base(),
            &format!("users/me/messages/{}/trash", urlencode(id)),
            &[],
        )?;
        let sent = write(
            cx,
            cipher,
            config,
            GoogleWrite {
                method: Method::POST,
                url,
                body: None,
                operation: "gmail-trash",
            },
            deadline,
        )
        .await?;
        match sent {
            Ok(r) if (200..300).contains(&r.status) => trashed.push(id.clone()),
            Ok(r) => {
                if !trashed.is_empty() {
                    return Ok(Ok(json!({
                        "result": "partial",
                        "trashedIds": trashed,
                        "status": r.status,
                    })));
                }
                return Ok(Err(refused(&r, "gmail-trash")));
            }
            Err(failure) => {
                if !trashed.is_empty() {
                    return Ok(Ok(json!({
                        "result": "partial",
                        "trashedIds": trashed,
                        "signIn": failure.sign_in,
                    })));
                }
                return Ok(Err(failure));
            }
        }
    }
    Ok(Ok(json!({"result":"ok","trashedIds":trashed})))
}

async fn gmail_labels_list(
    cx: &DataContext,
    cipher: &JsonSecretCipher,
    config: &GoogleConfig,
    deadline: Instant,
) -> Result<Answer> {
    let url = list_url(config.gmail_base(), "users/me/labels", &[])?;
    let sent = write(
        cx,
        cipher,
        config,
        GoogleWrite {
            method: Method::GET,
            url,
            body: None,
            operation: "gmail-labels-list",
        },
        deadline,
    )
    .await?;
    Ok(sent.and_then(|r| {
        if !(200..300).contains(&r.status) {
            return Err(refused(&r, "gmail-labels-list"));
        }
        let labels: Vec<Value> = r.body["labels"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|l| {
                let id = l["id"].as_str()?;
                let name = l["name"].as_str()?;
                Some(json!({
                    "id": id,
                    "name": name,
                    "type": l["type"].as_str().unwrap_or("user"),
                }))
            })
            .collect();
        Ok(json!({"result":"ok","labels":labels}))
    }))
}

async fn gmail_label_create(
    cx: &DataContext,
    cipher: &JsonSecretCipher,
    config: &GoogleConfig,
    p: &Value,
    deadline: Instant,
) -> Result<Answer> {
    let name = store::text(p, "name")?.trim();
    if name.is_empty() || name.len() > GMAIL_LABEL_NAME_MAX {
        bail!("Invalid label name");
    }
    let url = list_url(config.gmail_base(), "users/me/labels", &[])?;
    let sent = write(
        cx,
        cipher,
        config,
        GoogleWrite {
            method: Method::POST,
            url,
            body: Some(json!({
                "name": name,
                "labelListVisibility": "labelShow",
                "messageListVisibility": "show",
            })),
            operation: "gmail-label-create",
        },
        deadline,
    )
    .await?;
    Ok(sent.and_then(|r| match r.status {
        200..=299 => Ok(json!({"result":"ok","id":r.body["id"],"name":r.body["name"]})),
        409 => Ok(json!({"result":"exists"})),
        _ => Err(refused(&r, "gmail-label-create")),
    }))
}

const RAW_MAX: usize = 25 * 1024 * 1024;

async fn gmail_profile(
    cx: &DataContext,
    cipher: &JsonSecretCipher,
    config: &GoogleConfig,
    deadline: Instant,
) -> Result<Answer> {
    let url = list_url(config.gmail_base(), "users/me/profile", &[])?;
    let sent = write(
        cx,
        cipher,
        config,
        GoogleWrite {
            method: Method::GET,
            url,
            body: None,
            operation: "gmail-profile",
        },
        deadline,
    )
    .await?;
    Ok(sent.and_then(|r| {
        if !(200..300).contains(&r.status) {
            return Err(refused(&r, "gmail-profile"));
        }
        let email = r.body["emailAddress"]
            .as_str()
            .map(str::trim)
            .filter(|e| !e.is_empty())
            .ok_or_else(|| Failure {
                status: Some(r.status),
                reason: Some("missing-email-address".into()),
                operation: "gmail-profile",
                sign_in: false,
            })?;
        Ok(json!({"result":"ok","emailAddress":email}))
    }))
}

async fn gmail_get_raw(
    cx: &DataContext,
    cipher: &JsonSecretCipher,
    config: &GoogleConfig,
    p: &Value,
    deadline: Instant,
) -> Result<Answer> {
    use base64::Engine;
    let id = store::text(p, "messageId")?.trim();
    if id.is_empty() {
        bail!("Missing messageId");
    }
    let url = list_url(
        config.gmail_base(),
        &format!("users/me/messages/{}", urlencode(id)),
        &[("format", "raw")],
    )?;
    let sent = write(
        cx,
        cipher,
        config,
        GoogleWrite {
            method: Method::GET,
            url,
            body: None,
            operation: "gmail-get-raw",
        },
        deadline,
    )
    .await?;
    Ok(sent.and_then(|r| {
        if r.status == 404 {
            return Ok(json!({"result":"gone"}));
        }
        if !(200..300).contains(&r.status) {
            return Err(refused(&r, "gmail-get-raw"));
        }
        let encoded = r.body["raw"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| Failure {
                status: Some(r.status),
                reason: Some("missing-raw".into()),
                operation: "gmail-get-raw",
                sign_in: false,
            })?;
        let decoded = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(encoded.trim_end_matches('='))
            .map_err(|_| Failure {
                status: Some(r.status),
                reason: Some("invalid-raw".into()),
                operation: "gmail-get-raw",
                sign_in: false,
            })?;
        if decoded.len() > RAW_MAX {
            return Ok(json!({"result":"too_large"}));
        }
        Ok(json!({
            "result": "ok",
            "rawBase64": encoded.trim_end_matches('='),
            "threadId": r.body["threadId"],
        }))
    }))
}

async fn freebusy(
    cx: &DataContext,
    cipher: &JsonSecretCipher,
    config: &GoogleConfig,
    p: &Value,
    deadline: Instant,
) -> Result<Answer> {
    let calendar = calendar_id(p);
    let body = json!({
        "timeMin": store::text(p, "timeMin")?, "timeMax": store::text(p, "timeMax")?,
        "items": [{"id": calendar}],
    });
    let url = list_url(config.calendar_base(), "freeBusy", &[])?;
    let sent = write(
        cx,
        cipher,
        config,
        GoogleWrite {
            method: Method::POST,
            url,
            body: Some(body),
            operation: "calendar-freebusy",
        },
        deadline,
    )
    .await?;
    Ok(sent.and_then(|r| {
        if !(200..300).contains(&r.status) {
            return Err(refused(&r, "calendar-freebusy"));
        }
        let busy = r.body["calendars"][calendar]["busy"].clone();
        Ok(json!({"result":"ok","busy":if busy.is_array() { busy } else { json!([]) }}))
    }))
}

async fn insert(
    cx: &DataContext,
    cipher: &JsonSecretCipher,
    config: &GoogleConfig,
    p: &Value,
    deadline: Instant,
) -> Result<Answer> {
    if !p["event"].is_object() {
        bail!("Missing event");
    }
    let url = calendar_url(
        config,
        calendar_id(p),
        "/events",
        p["sendUpdates"].as_str(),
    )?;
    let sent = write(
        cx,
        cipher,
        config,
        GoogleWrite {
            method: Method::POST,
            url,
            body: Some(p["event"].clone()),
            operation: "calendar-insert",
        },
        deadline,
    )
    .await?;
    Ok(sent.and_then(|r| match r.status {
        200..=299 => Ok(json!({"result":"ok","created":true,"eventId":r.body["id"]})),
        // The same event id twice means the event is already there.
        409 => Ok(json!({"result":"ok","created":false,"eventId":p["event"]["id"]})),
        _ => Err(refused(&r, "calendar-insert")),
    }))
}

async fn patch(
    cx: &DataContext,
    cipher: &JsonSecretCipher,
    config: &GoogleConfig,
    p: &Value,
    deadline: Instant,
) -> Result<Answer> {
    let event = store::text(p, "eventId")?;
    let mut body = serde_json::Map::new();
    for field in [
        "start",
        "end",
        "summary",
        "location",
        "description",
        "attendees",
    ] {
        if let Some(value) = p.get(field).filter(|v| !v.is_null()) {
            body.insert(field.into(), value.clone());
        }
    }
    if body.is_empty() {
        bail!("Empty calendar patch");
    }
    let url = calendar_url(
        config,
        calendar_id(p),
        &format!("/events/{}", urlencode(event)),
        p["sendUpdates"].as_str(),
    )?;
    let sent = write(
        cx,
        cipher,
        config,
        GoogleWrite {
            method: Method::PATCH,
            url,
            body: Some(Value::Object(body)),
            operation: "calendar-patch",
        },
        deadline,
    )
    .await?;
    Ok(sent.and_then(|r| match r.status {
        200..=299 => Ok(json!({"result":"ok","eventId":r.body["id"]})),
        404 | 410 => Ok(json!({"result":"gone"})),
        _ => Err(refused(&r, "calendar-patch")),
    }))
}

async fn delete(
    cx: &DataContext,
    cipher: &JsonSecretCipher,
    config: &GoogleConfig,
    p: &Value,
    deadline: Instant,
) -> Result<Answer> {
    let event = store::text(p, "eventId")?;
    let url = calendar_url(
        config,
        calendar_id(p),
        &format!("/events/{}", urlencode(event)),
        p["sendUpdates"].as_str(),
    )?;
    let sent = write(
        cx,
        cipher,
        config,
        GoogleWrite {
            method: Method::DELETE,
            url,
            body: None,
            operation: "calendar-delete",
        },
        deadline,
    )
    .await?;
    Ok(sent.and_then(|r| match r.status {
        200..=299 => Ok(json!({"result":"ok","deleted":"deleted"})),
        404 | 410 => Ok(json!({"result":"ok","deleted":"already-gone"})),
        _ => Err(refused(&r, "calendar-delete")),
    }))
}

/// A mail send over SMTP, or a draft saved with APPEND. The login comes from the sealed
/// secret of the person's own account.
async fn imap(
    cx: &DataContext,
    cipher: &JsonSecretCipher,
    config: &MailConfig,
    id: Uuid,
    request: &Request,
    deadline: Instant,
) -> Result<Value> {
    let p = &request.parameters;
    let text = mime(p)?;
    let Some(login) = login(cx, cipher, config, id).await? else {
        return Ok(json!({"result":"inactive"}));
    };
    // The package never learns the login name, so the host adds the sender header.
    let text = format!(
        "From: {}\r\n{text}",
        login.username.replace(['\r', '\n'], "")
    );
    let text = text.as_str();
    let left = deadline.saturating_duration_since(Instant::now());
    // Set once the mail has gone, so a later stall cannot turn the send into a reported failure.
    let gone = std::cell::Cell::new(false);
    let work = async {
        if request.resource == "connectors.write-imap-send" {
            let to: lettre::Address = store::text(p, "to")?
                .parse()
                .map_err(|_| anyhow!("Invalid recipient"))?;
            let from: lettre::Address = login
                .username
                .parse()
                .map_err(|_| anyhow!("Invalid sender"))?;
            let envelope = Envelope::new(Some(from), vec![to])?;
            let Some(transport) = smtp_transport(
                &login.servers,
                &login.trust,
                &login.username,
                &login.password,
            ) else {
                return Ok(json!({"result":"unreachable"}));
            };
            if let Err(e) = transport.send_raw(&envelope, text.as_bytes()).await {
                let tls = is_tls_error(&e) || e.is_tls();
                let auth = e
                    .status()
                    .is_some_and(|c| matches!(u16::from(c), 530 | 534 | 535 | 538));
                let result = if auth {
                    "auth_failed"
                } else if tls {
                    "tls_failed"
                } else {
                    "failed"
                };
                return Ok(json!({"result":result}));
            }
            gone.set(true);
            // The copy in Sent is best effort. The mail has already gone.
            let filed = file(&login, text, true).await;
            return Ok(json!({"result":"ok","filed":filed.is_ok()}));
        }
        match file(&login, text, false).await {
            Ok(()) => Ok(json!({"result":"ok"})),
            Err(fail) => Ok(fail.answer()),
        }
    };
    match tokio::time::timeout(left, work).await {
        Ok(answer) => answer,
        Err(_) if gone.get() => Ok(json!({"result":"ok","filed":false})),
        Err(_) => Ok(json!({"result":"unreachable"})),
    }
}

/// Saves a copy in the Sent folder, or a draft in the Drafts folder, creating it when missing.
async fn file(
    login: &crate::imap_sync::Login,
    text: &str,
    sent: bool,
) -> std::result::Result<(), crate::imap_sync::Fail> {
    use crate::imap_sync::Fail;
    use async_imap::types::NameAttribute;
    let mut session = open(login).await?;
    let wanted = if sent {
        NameAttribute::Sent
    } else {
        NameAttribute::Drafts
    };
    let fallback = if sent { "Sent" } else { "Drafts" };
    let names: Vec<_> = session
        .list(Some(""), Some("*"))
        .await
        .map_err(|_| Fail::Unreachable)?
        .try_collect()
        .await
        .map_err(|_| Fail::Unreachable)?;
    let found = names
        .iter()
        .find(|n| n.attributes().contains(&wanted))
        .or_else(|| {
            names
                .iter()
                .find(|n| n.name().eq_ignore_ascii_case(fallback))
        })
        .map(|n| n.name().to_string());
    let folder = match found {
        Some(name) => name,
        None => {
            session
                .create(fallback)
                .await
                .map_err(|_| Fail::Unreachable)?;
            fallback.to_string()
        }
    };
    let flags = if sent { "(\\Seen)" } else { "(\\Draft)" };
    let outcome = session
        .append(&folder, Some(flags), None, text.as_bytes())
        .await
        .map_err(|_| Fail::Unreachable);
    let _ = session.logout().await;
    outcome
}

#[cfg(test)]
mod calendar_tests {
    use super::*;

    #[test]
    fn calendar_url_adds_send_updates_only_for_valid_values() {
        let cfg = GoogleConfig::production();
        let plain = calendar_url(&cfg, "primary", "/events", None).unwrap();
        assert!(plain.query().unwrap_or("").is_empty(), "{plain}");
        let all = calendar_url(&cfg, "primary", "/events", Some("all")).unwrap();
        assert_eq!(all.query(), Some("sendUpdates=all"));
        let invalid = calendar_url(&cfg, "primary", "/events", Some("bogus")).unwrap();
        assert!(invalid.query().unwrap_or("").is_empty(), "{invalid}");
    }

    #[test]
    fn batch_modify_body_validates_ids_and_omits_empty_label_lists() {
        assert!(batch_modify_body(&json!({"ids":[],"removeLabelIds":["INBOX"]})).is_err());
        assert!(batch_modify_body(&json!({"ids":["m1"]})).is_err());
        let body = batch_modify_body(&json!({
            "ids": ["m1", "m2"],
            "removeLabelIds": ["INBOX"]
        }))
        .unwrap();
        assert_eq!(body["ids"], json!(["m1", "m2"]));
        assert_eq!(body["removeLabelIds"], json!(["INBOX"]));
        assert!(body.get("addLabelIds").is_none());
    }
}
