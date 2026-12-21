//! Gmail mail actions (`email.markRead`, `email.archive`, `email.label`, `email.trash`).
//!
//! Every action runs on the Gmail API over the signed-in person's Personal Google app OAuth
//! connection (never IMAP). Row 1 of the decision table requires an active `google` account
//! with `gmail.modify` scope and the Email feature grant enabled; generic IMAP accounts and
//! Gmail app-password accounts are refused before any card, pointing to Connect Google.
use crate::{grants, kv, Error, Result};
use moss_module_sdk::{Client, Host};
use serde_json::{json, Value};

const GMAIL_MODIFY_SCOPE: &str = "https://www.googleapis.com/auth/gmail.modify";
const MAX_BATCH: usize = 50;
const MAX_TRASH_BATCH: usize = 10;
const MAX_CHANGED_ROWS: usize = 32;
const MAX_LABEL_LEN: usize = 200;

const SAFE_SYSTEM_LABELS: &[&str] = &["STARRED", "IMPORTANT"];
const RESERVED_SYSTEM_LABELS: &[&str] = &[
    "TRASH", "SPAM", "INBOX", "UNREAD", "SENT", "DRAFT", "CHAT",
];

const GONE: &str = "That message isn't in your inbox anymore — it may have been removed.";
const CONNECT: &str = "Connect Google in Settings to use Gmail mail actions.";
const NOT_GOOGLE: &str =
    "Mail actions require a connected Google account — connect Google in Settings.";
const NO_SCOPE: &str =
    "Your Google connection doesn't have mail modification permission yet — reconnect Google in Settings.";
const DISABLED: &str = "Email access is disabled for this Google account in Settings.";
const REFRESH: &str = "Couldn't refresh your Google access — reconnect Google in Settings.";
const FAILED: &str = "Couldn't update Gmail right now — try again.";
const LABEL_FAILED: &str = "Couldn't read or create that Gmail label right now — try again.";
const RESERVED_LABEL: &str =
    "System labels like Trash, Spam, Inbox, Unread, Sent, or Draft can't be applied with Label — use the dedicated action instead.";
const MIXED_ACCOUNTS: &str = "All messages in one action must belong to the same Gmail account.";

struct ResolvedMessage {
    external_id: String,
    sender: String,
    subject: String,
    received_at: String,
}

struct BatchContext {
    account_id: String,
    messages: Vec<ResolvedMessage>,
}

fn clean(value: &str) -> String {
    value.replace(['\r', '\n'], " ").trim().to_string()
}

fn parse_ids(parameters: &Value, max: usize) -> std::result::Result<Vec<String>, Error> {
    let Some(raw) = parameters["messageIds"].as_array() else {
        return Err(Error::new(400, "messageIds must be a non-empty list"));
    };
    let mut ids = Vec::new();
    for item in raw {
        let Some(s) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) else {
            return Err(Error::new(400, "Each messageId must be a non-empty string"));
        };
        if !ids.iter().any(|existing| existing == s) {
            ids.push(s.to_string());
        }
    }
    if ids.is_empty() {
        return Err(Error::new(400, "At least one messageId is required"));
    }
    if ids.len() > max {
        return Err(Error::new(
            400,
            format!("At most {max} messages can be changed in one action"),
        ));
    }
    Ok(ids)
}

fn max_batch_for(tool: &str) -> usize {
    if tool == "email.trash" {
        MAX_TRASH_BATCH
    } else {
        MAX_BATCH
    }
}

fn is_reserved_system_label(name: &str) -> bool {
    let upper = name.trim().to_ascii_uppercase();
    RESERVED_SYSTEM_LABELS.contains(&upper.as_str()) || upper.starts_with("CATEGORY_")
}

fn parse_read_flag(parameters: &Value) -> std::result::Result<bool, Error> {
    parameters["read"]
        .as_bool()
        .ok_or_else(|| Error::new(400, "read must be true or false"))
}

fn parse_label_name(parameters: &Value) -> std::result::Result<String, Error> {
    let name = clean(parameters["label"].as_str().unwrap_or(""));
    if name.is_empty() || name.len() > MAX_LABEL_LEN {
        return Err(Error::new(
            400,
            "A label name is required and must be under 200 characters",
        ));
    }
    Ok(name)
}

fn parse_remove_inbox(parameters: &Value) -> bool {
    parameters["removeFromInbox"].as_bool().unwrap_or(false)
}

/// Resolves every requested message from saved owner-only email data and enforces Row 1:
/// an active `google` account with `gmail.modify` scope and Email grant enabled.
fn resolve(
    host: &impl Host,
    ids: &[String],
) -> Result<std::result::Result<BatchContext, (&'static str, &'static str)>> {
    let setup = kv(host, "get", "connectors.context-setup", json!({}))?;
    let accounts = setup["accounts"].as_array();
    let mut account_id: Option<String> = None;
    let mut messages = Vec::with_capacity(ids.len());

    for id in ids {
        let found = Client(host).api("email", "replyContext", json!({"cacheMessageId": id}))?;
        if found.is_null() {
            return Ok(Err(("email-message-not-found", GONE)));
        }
        let msg_account = found["accountId"].as_str().unwrap_or("").to_string();
        if msg_account.is_empty() {
            return Ok(Err(("mail-connection-missing", CONNECT)));
        }
        let account = accounts
            .into_iter()
            .flatten()
            .find(|a| a["id"] == msg_account.as_str());
        let Some(account) = account.filter(|a| a["status"] == "active") else {
            return Ok(Err(("mail-connection-missing", CONNECT)));
        };
        if account["providerType"].as_str() != Some("google") {
            return Ok(Err(("mail-connection-missing", NOT_GOOGLE)));
        }
        let has_scope = account["scopes"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|s| s.as_str() == Some(GMAIL_MODIFY_SCOPE));
        if !has_scope {
            return Ok(Err(("mail-connection-missing", NO_SCOPE)));
        }
        if !grants::is_granted(&setup["grants"][msg_account.as_str()], "email") {
            return Ok(Err(("mail-connection-missing", DISABLED)));
        }
        if let Some(expected) = &account_id {
            if expected != &msg_account {
                return Ok(Err(("mail-action-failed", MIXED_ACCOUNTS)));
            }
        } else {
            account_id = Some(msg_account);
        }
        let external_id = clean(found["externalId"].as_str().unwrap_or(""));
        if external_id.is_empty() {
            return Ok(Err(("email-message-not-found", GONE)));
        }
        let sender = clean(found["sender"].as_str().unwrap_or("Unknown sender"));
        let subject = clean(found["subject"].as_str().unwrap_or("(no subject)"));
        let received_at = clean(found["receivedAt"].as_str().unwrap_or(""));
        messages.push(ResolvedMessage {
            external_id,
            sender: if sender.is_empty() {
                "Unknown sender".into()
            } else {
                sender
            },
            subject: if subject.is_empty() {
                "(no subject)".into()
            } else {
                subject
            },
            received_at,
        });
    }

    Ok(Ok(BatchContext {
        account_id: account_id.unwrap_or_default(),
        messages,
    }))
}

fn is_label_allowed(label: &Value) -> bool {
    let kind = label["type"].as_str().unwrap_or("user");
    if kind == "user" {
        return true;
    }
    label["id"]
        .as_str()
        .is_some_and(|id| SAFE_SYSTEM_LABELS.contains(&id))
}

fn find_label(labels: &[Value], name: &str) -> Option<(String, String)> {
    let exact = labels.iter().filter(|l| is_label_allowed(l)).find_map(|l| {
        let id = l["id"].as_str()?;
        let lname = l["name"].as_str()?;
        (lname == name).then(|| (id.to_string(), lname.to_string()))
    });
    if exact.is_some() {
        return exact;
    }
    labels.iter().filter(|l| is_label_allowed(l)).find_map(|l| {
        let id = l["id"].as_str()?;
        let lname = l["name"].as_str()?;
        lname
            .eq_ignore_ascii_case(name)
            .then(|| (id.to_string(), lname.to_string()))
    })
}

fn list_labels(
    host: &impl Host,
    account_id: &str,
) -> Result<std::result::Result<Vec<Value>, (&'static str, &'static str)>> {
    let reply = kv(
        host,
        "get",
        "connectors.write-gmail-labels-list",
        json!({"accountId": account_id}),
    )?;
    Ok(match reply["result"].as_str() {
        Some("ok") => Ok(reply["labels"].as_array().cloned().unwrap_or_default()),
        Some("inactive") => Err(("mail-connection-missing", CONNECT)),
        Some("auth_failed") => Err(("mail-connection-missing", REFRESH)),
        _ => Err(("mail-label-missing", LABEL_FAILED)),
    })
}

fn message_summary(msg: &ResolvedMessage, include_date: bool) -> String {
    if include_date && !msg.received_at.is_empty() {
        format!("{} — {} ({})", msg.sender, msg.subject, msg.received_at)
    } else {
        format!("{} — {}", msg.sender, msg.subject)
    }
}

fn single_fields(msg: &ResolvedMessage, include_date: bool) -> Vec<Value> {
    let mut fields = vec![
        json!({"label": "From", "value": msg.sender}),
        json!({"label": "Subject", "value": msg.subject}),
    ];
    if include_date && !msg.received_at.is_empty() {
        fields.push(json!({"label": "Date", "value": msg.received_at}));
    }
    fields
}

fn batch_fields(messages: &[ResolvedMessage], include_date: bool) -> Vec<Value> {
    messages
        .iter()
        .enumerate()
        .map(|(i, msg)| {
            json!({
                "label": format!("Message {}", i + 1),
                "value": message_summary(msg, include_date),
            })
        })
        .collect()
}

/// Builds the approval card for a mail action without writing anything to Gmail.
pub fn prepare(host: &impl Host, tool: &str, parameters: &Value) -> Result<Value> {
    let ids = parse_ids(parameters, max_batch_for(tool))?;
    let read_flag = if tool == "email.markRead" {
        Some(parse_read_flag(parameters)?)
    } else {
        None
    };
    let label_name = if tool == "email.label" {
        let name = parse_label_name(parameters)?;
        if is_reserved_system_label(&name) {
            return Err(Error::new(409, RESERVED_LABEL));
        }
        Some(name)
    } else {
        None
    };
    let remove_inbox = if tool == "email.label" {
        parse_remove_inbox(parameters)
    } else {
        false
    };

    let ctx = match resolve(host, &ids)? {
        Ok(ctx) => ctx,
        Err((_, message)) => return Err(Error::new(409, message)),
    };

    let is_batch = ctx.messages.len() > 1;
    let (title, fields) = match tool {
        "email.archive" => {
            let title = if is_batch {
                "Archive these emails?"
            } else {
                "Archive this email?"
            };
            let fields = if is_batch {
                batch_fields(&ctx.messages, true)
            } else {
                single_fields(&ctx.messages[0], true)
            };
            (title, fields)
        }
        "email.trash" => {
            let fields = if is_batch {
                batch_fields(&ctx.messages, true)
            } else {
                single_fields(&ctx.messages[0], true)
            };
            ("Move to Trash?", fields)
        }
        "email.markRead" => {
            let title = if read_flag.unwrap_or(true) {
                "Mark as read?"
            } else {
                "Mark as unread?"
            };
            let fields = if is_batch {
                batch_fields(&ctx.messages, false)
            } else {
                single_fields(&ctx.messages[0], false)
            };
            (title, fields)
        }
        "email.label" => {
            let requested = label_name.unwrap_or_default();
            let labels = match list_labels(host, &ctx.account_id)? {
                Ok(labels) => labels,
                Err((_, message)) => return Err(Error::new(409, message)),
            };
            let label_display = match find_label(&labels, &requested) {
                Some((_, existing)) => existing,
                None => format!("{requested} (New label)"),
            };
            let title = if is_batch {
                "Label these emails?"
            } else {
                "Label this email?"
            };
            let fields = if is_batch {
                let mut rows = vec![json!({"label": "Label", "value": label_display})];
                if remove_inbox {
                    rows.push(json!({"label": "Move", "value": "Remove from Inbox"}));
                }
                rows.extend(batch_fields(&ctx.messages, false));
                rows
            } else {
                let mut rows = single_fields(&ctx.messages[0], false);
                rows.push(json!({"label": "Label", "value": label_display}));
                if remove_inbox {
                    rows.push(json!({"label": "Move", "value": "Remove from Inbox"}));
                }
                rows
            };
            (title, fields)
        }
        _ => return Err(Error::new(400, "Unknown email action")),
    };

    let mut card = json!({
        "title": title,
        "fields": fields,
    });
    if is_batch {
        card["batch"] = json!(true);
    }
    Ok(card)
}

fn outcome_err(action: &str, code: &str, message: &str) -> Value {
    json!({
        "data": {
            "ok": false,
            "action": action,
            "code": code,
            "message": message,
        }
    })
}

fn changed_rows(messages: &[ResolvedMessage], before: &str, after: &str) -> Vec<Value> {
    let mut rows = Vec::new();
    let limit = if messages.len() > MAX_CHANGED_ROWS {
        MAX_CHANGED_ROWS - 1
    } else {
        messages.len()
    };
    for msg in messages.iter().take(limit) {
        let label = if msg.subject.len() <= 100 {
            msg.subject.clone()
        } else {
            let mut end = 96;
            while !msg.subject.is_char_boundary(end) {
                end -= 1;
            }
            format!("{}…", &msg.subject[..end])
        };
        rows.push(json!({
            "label": label,
            "before": before,
            "after": after,
        }));
    }
    if messages.len() > MAX_CHANGED_ROWS {
        let rest = messages.len() - limit;
        rows.push(json!({
            "label": format!("And {rest} more"),
            "before": before,
            "after": after,
        }));
    }
    rows
}

fn map_write_error(reply: &Value) -> (&'static str, &'static str) {
    match reply["result"].as_str() {
        Some("inactive") => ("mail-connection-missing", CONNECT),
        Some("auth_failed") => ("mail-connection-missing", REFRESH),
        _ => ("mail-action-failed", FAILED),
    }
}

/// Runs a Gmail mail action after approval (or when the person switched asking off).
pub fn run(host: &impl Host, tool: &str, parameters: &Value) -> Result<Value> {
    let action = match tool {
        "email.markRead" => "mark_read",
        "email.archive" => "archive",
        "email.label" => "label",
        "email.trash" => "trash",
        _ => return Err(Error::new(404, "Unknown email action")),
    };
    let ids = parse_ids(parameters, max_batch_for(tool))?;
    let read_flag = if tool == "email.markRead" {
        Some(parse_read_flag(parameters)?)
    } else {
        None
    };
    let label_name = if tool == "email.label" {
        let name = parse_label_name(parameters)?;
        if is_reserved_system_label(&name) {
            return Ok(outcome_err(action, "mail-label-missing", RESERVED_LABEL));
        }
        Some(name)
    } else {
        None
    };
    let remove_inbox = if tool == "email.label" {
        parse_remove_inbox(parameters)
    } else {
        false
    };

    let ctx = match resolve(host, &ids)? {
        Ok(ctx) => ctx,
        Err((code, message)) => return Ok(outcome_err(action, code, message)),
    };
    let external_ids: Vec<&str> = ctx
        .messages
        .iter()
        .map(|m| m.external_id.as_str())
        .collect();

    match tool {
        "email.markRead" => {
            let read = read_flag.unwrap_or(true);
            let params = if read {
                json!({
                    "accountId": ctx.account_id,
                    "ids": external_ids,
                    "removeLabelIds": ["UNREAD"],
                })
            } else {
                json!({
                    "accountId": ctx.account_id,
                    "ids": external_ids,
                    "addLabelIds": ["UNREAD"],
                })
            };
            let wrote = kv(host, "set", "connectors.write-gmail-batch-modify", params)?;
            if wrote["result"] != "ok" {
                let (code, msg) = map_write_error(&wrote);
                return Ok(outcome_err(action, code, msg));
            }
            let (before, after) = if read {
                ("Unread", "Read")
            } else {
                ("Read", "Unread")
            };
            Ok(json!({
                "data": {
                    "ok": true,
                    "action": action,
                    "read": read,
                    "count": ctx.messages.len(),
                    "changed": changed_rows(&ctx.messages, before, after),
                }
            }))
        }
        "email.archive" => {
            let wrote = kv(
                host,
                "set",
                "connectors.write-gmail-batch-modify",
                json!({
                    "accountId": ctx.account_id,
                    "ids": external_ids,
                    "removeLabelIds": ["INBOX"],
                }),
            )?;
            if wrote["result"] != "ok" {
                let (code, msg) = map_write_error(&wrote);
                return Ok(outcome_err(action, code, msg));
            }
            Ok(json!({
                "data": {
                    "ok": true,
                    "action": action,
                    "count": ctx.messages.len(),
                    "changed": changed_rows(&ctx.messages, "In Inbox", "Archived"),
                }
            }))
        }
        "email.label" => {
            let requested = label_name.unwrap_or_default();
            let labels = match list_labels(host, &ctx.account_id)? {
                Ok(labels) => labels,
                Err((code, msg)) => return Ok(outcome_err(action, code, msg)),
            };
            let (label_id, resolved_name, created_label) = match find_label(&labels, &requested) {
                Some((id, name)) => (id, name, false),
                None => {
                    let created = kv(
                        host,
                        "set",
                        "connectors.write-gmail-label-create",
                        json!({"accountId": ctx.account_id, "name": requested}),
                    )?;
                    match created["result"].as_str() {
                        Some("ok") => {
                            let id = created["id"].as_str().unwrap_or("").to_string();
                            let name = created["name"]
                                .as_str()
                                .unwrap_or(&requested)
                                .to_string();
                            if id.is_empty() {
                                return Ok(outcome_err(action, "mail-label-missing", LABEL_FAILED));
                            }
                            (id, name, true)
                        }
                        Some("exists") => {
                            let refreshed = match list_labels(host, &ctx.account_id)? {
                                Ok(labels) => labels,
                                Err((code, msg)) => return Ok(outcome_err(action, code, msg)),
                            };
                            let Some((id, name)) = find_label(&refreshed, &requested) else {
                                return Ok(outcome_err(action, "mail-label-missing", LABEL_FAILED));
                            };
                            (id, name, false)
                        }
                        Some("inactive") => {
                            return Ok(outcome_err(action, "mail-connection-missing", CONNECT))
                        }
                        Some("auth_failed") => {
                            return Ok(outcome_err(action, "mail-connection-missing", REFRESH))
                        }
                        _ => return Ok(outcome_err(action, "mail-label-missing", LABEL_FAILED)),
                    }
                }
            };
            let mut params = json!({
                "accountId": ctx.account_id,
                "ids": external_ids,
                "addLabelIds": [label_id],
            });
            if remove_inbox {
                params["removeLabelIds"] = json!(["INBOX"]);
            }
            let wrote = kv(host, "set", "connectors.write-gmail-batch-modify", params)?;
            if wrote["result"] != "ok" {
                let (code, msg) = map_write_error(&wrote);
                return Ok(outcome_err(action, code, msg));
            }
            let (before, after) = if remove_inbox {
                ("In Inbox", format!("Moved to {resolved_name}"))
            } else {
                ("Not labeled", format!("Labeled {resolved_name}"))
            };
            Ok(json!({
                "data": {
                    "ok": true,
                    "action": action,
                    "labelId": label_id,
                    "labelName": resolved_name,
                    "createdLabel": created_label,
                    "count": ctx.messages.len(),
                    "changed": changed_rows(&ctx.messages, before, &after),
                }
            }))
        }
        "email.trash" => {
            let wrote = kv(
                host,
                "set",
                "connectors.write-gmail-trash",
                json!({
                    "accountId": ctx.account_id,
                    "ids": external_ids,
                }),
            )?;
            if wrote["result"] == "partial" {
                let total = external_ids.len();
                let trashed_ids: Vec<&str> = wrote["trashedIds"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect();
                let trashed_msgs: Vec<ResolvedMessage> = ctx
                    .messages
                    .into_iter()
                    .filter(|m| trashed_ids.contains(&m.external_id.as_str()))
                    .collect();
                let moved = trashed_msgs.len();
                return Ok(json!({
                    "data": {
                        "ok": false,
                        "action": action,
                        "code": "mail-action-failed",
                        "count": moved,
                        "message": format!(
                            "Moved {moved} of {total} messages to Trash before Gmail stopped answering — try again for the rest."
                        ),
                        "changed": changed_rows(&trashed_msgs, "In mailbox", "Moved to Trash"),
                    }
                }));
            }
            if wrote["result"] != "ok" {
                let (code, msg) = map_write_error(&wrote);
                return Ok(outcome_err(action, code, msg));
            }
            Ok(json!({
                "data": {
                    "ok": true,
                    "action": action,
                    "count": ctx.messages.len(),
                    "changed": changed_rows(&ctx.messages, "In mailbox", "Moved to Trash"),
                }
            }))
        }
        _ => Err(Error::new(404, "Unknown email action")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct FakeHost {
        accounts: Value,
        grants: Value,
        messages: Vec<(String, Value)>,
        labels: Value,
        created_label: Value,
        write_reply: Value,
        calls: RefCell<Vec<(String, String, Value)>>,
    }

    impl FakeHost {
        fn google() -> Self {
            Self {
                accounts: json!([{
                    "id": "acc-g1",
                    "providerId": "google",
                    "providerType": "google",
                    "status": "active",
                    "scopes": [GMAIL_MODIFY_SCOPE]
                }]),
                grants: json!({"acc-g1": {"email": true, "calendar": true}}),
                messages: vec![
                    (
                        "c1".into(),
                        json!({
                            "accountId": "acc-g1",
                            "externalId": "gm-1",
                            "sender": "Ann <ann@example.com>",
                            "subject": "Weekly notes",
                            "receivedAt": "2026-12-20T09:00:00.000Z"
                        }),
                    ),
                    (
                        "c2".into(),
                        json!({
                            "accountId": "acc-g1",
                            "externalId": "gm-2",
                            "sender": "Ben <ben@example.com>",
                            "subject": "Receipts",
                            "receivedAt": "2026-12-20T10:00:00.000Z"
                        }),
                    ),
                    (
                        "c3".into(),
                        json!({
                            "accountId": "acc-g1",
                            "externalId": "gm-3",
                            "sender": "Cara <cara@example.com>",
                            "subject": "Flight itinerary",
                            "receivedAt": "2026-12-20T11:00:00.000Z"
                        }),
                    ),
                ],
                labels: json!([
                    {"id": "INBOX", "name": "INBOX", "type": "system"},
                    {"id": "Label_42", "name": "Receipts", "type": "user"}
                ]),
                created_label: json!({"result": "ok", "id": "Label_99", "name": "Taxes"}),
                write_reply: json!({"result": "ok"}),
                calls: RefCell::new(Vec::new()),
            }
        }

        fn writes(&self) -> Vec<(String, Value)> {
            self.calls
                .borrow()
                .iter()
                .filter(|(_, res, _)| res.starts_with("connectors.write-"))
                .map(|(_, res, p)| (res.clone(), p.clone()))
                .collect()
        }
    }

    impl Host for FakeHost {
        fn call(
            &self,
            port: &str,
            op: &str,
            resource: &str,
            params: Value,
        ) -> moss_module_sdk::Result<Value> {
            self.calls
                .borrow_mut()
                .push((op.to_string(), resource.to_string(), params.clone()));
            match (port, resource) {
                ("api", "email") => {
                    let id = params["parameters"]["cacheMessageId"]
                        .as_str()
                        .unwrap_or("");
                    Ok(self
                        .messages
                        .iter()
                        .find(|(k, _)| k == id)
                        .map_or(Value::Null, |(_, v)| v.clone()))
                }
                ("kv", "connectors.context-setup") => {
                    Ok(json!({"accounts": self.accounts, "grants": self.grants}))
                }
                ("kv", "connectors.write-gmail-labels-list") => {
                    Ok(json!({"result": "ok", "labels": self.labels}))
                }
                ("kv", "connectors.write-gmail-label-create") => Ok(self.created_label.clone()),
                ("kv", "connectors.write-gmail-batch-modify")
                | ("kv", "connectors.write-gmail-trash") => Ok(self.write_reply.clone()),
                _ => Err(moss_module_sdk::Error::new("unexpected call")),
            }
        }
    }

    #[test]
    fn trash_calls_gmail_trash_never_permanent_delete() {
        let h = FakeHost::google();
        let card = prepare(&h, "email.trash", &json!({"messageIds": ["c1"]})).unwrap();
        assert_eq!(card["title"], "Move to Trash?");
        assert!(card.get("batch").is_none());
        assert!(h.writes().is_empty(), "prepare must not write");

        let out = run(&h, "email.trash", &json!({"messageIds": ["c1"]})).unwrap();
        assert_eq!(out["data"]["ok"], true);
        assert_eq!(out["data"]["changed"][0]["after"], "Moved to Trash");
        let writes = h.writes();
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0].0, "connectors.write-gmail-trash");
        assert_eq!(writes[0].1["ids"], json!(["gm-1"]));
    }

    #[test]
    fn archive_removes_only_inbox_and_leaves_other_labels() {
        let h = FakeHost::google();
        let card = prepare(&h, "email.archive", &json!({"messageIds": ["c1"]})).unwrap();
        assert_eq!(card["title"], "Archive this email?");

        let out = run(&h, "email.archive", &json!({"messageIds": ["c1"]})).unwrap();
        assert_eq!(out["data"]["ok"], true);
        assert_eq!(out["data"]["changed"][0]["after"], "Archived");
        let writes = h.writes();
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0].0, "connectors.write-gmail-batch-modify");
        assert_eq!(writes[0].1["ids"], json!(["gm-1"]));
        assert_eq!(writes[0].1["removeLabelIds"], json!(["INBOX"]));
        assert!(writes[0].1.get("addLabelIds").is_none());
    }

    #[test]
    fn label_matches_id_from_labels_list_not_name() {
        let h = FakeHost::google();
        let card = prepare(
            &h,
            "email.label",
            &json!({"messageIds": ["c1"], "label": "receipts"}),
        )
        .unwrap();
        assert_eq!(card["title"], "Label this email?");
        assert_eq!(card["fields"][2]["label"], "Label");
        assert_eq!(card["fields"][2]["value"], "Receipts");

        let out = run(
            &h,
            "email.label",
            &json!({"messageIds": ["c1"], "label": "receipts"}),
        )
        .unwrap();
        assert_eq!(out["data"]["ok"], true);
        assert_eq!(out["data"]["labelId"], "Label_42");
        assert_eq!(out["data"]["createdLabel"], false);
        let modify = h
            .writes()
            .into_iter()
            .find(|(r, _)| r == "connectors.write-gmail-batch-modify")
            .unwrap();
        assert_eq!(modify.1["addLabelIds"], json!(["Label_42"]));
    }

    #[test]
    fn batch_of_three_gives_one_card_with_three_rows_and_one_batch_modify() {
        let h = FakeHost::google();
        let params = json!({"messageIds": ["c1", "c2", "c3"]});
        let card = prepare(&h, "email.archive", &params).unwrap();
        assert_eq!(card["batch"], true);
        assert_eq!(card["fields"].as_array().unwrap().len(), 3);

        let out = run(&h, "email.archive", &params).unwrap();
        assert_eq!(out["data"]["ok"], true);
        assert_eq!(out["data"]["count"], 3);
        assert_eq!(out["data"]["changed"].as_array().unwrap().len(), 3);
        let writes = h.writes();
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0].0, "connectors.write-gmail-batch-modify");
        assert_eq!(writes[0].1["ids"], json!(["gm-1", "gm-2", "gm-3"]));
    }

    #[test]
    fn new_label_shows_new_label_on_card_and_creates_only_on_run() {
        let h = FakeHost::google();
        let params = json!({"messageIds": ["c1"], "label": "Taxes"});
        let card = prepare(&h, "email.label", &params).unwrap();
        assert_eq!(card["fields"][2]["label"], "Label");
        assert!(
            card["fields"][2]["value"]
                .as_str()
                .unwrap()
                .contains("New label"),
            "{card}"
        );
        assert!(
            h.writes()
                .iter()
                .all(|(r, _)| r != "connectors.write-gmail-label-create"),
            "prepare must never create a label"
        );

        let out = run(&h, "email.label", &params).unwrap();
        assert_eq!(out["data"]["ok"], true);
        assert_eq!(out["data"]["labelId"], "Label_99");
        assert_eq!(out["data"]["createdLabel"], true);
        let writes = h.writes();
        assert!(writes
            .iter()
            .any(|(r, p)| r == "connectors.write-gmail-label-create" && p["name"] == "Taxes"));
        assert!(writes.iter().any(|(r, p)| {
            r == "connectors.write-gmail-batch-modify" && p["addLabelIds"] == json!(["Label_99"])
        }));
    }

    #[test]
    fn generic_imap_and_app_password_accounts_are_refused_before_any_card() {
        for provider in ["imap-fastmail", "imap-gmail"] {
            let mut h = FakeHost::google();
            h.accounts = json!([{
                "id": "acc-g1",
                "providerId": provider,
                "providerType": "imap",
                "status": "active",
                "scopes": ["email.read"]
            }]);
            let err = prepare(&h, "email.archive", &json!({"messageIds": ["c1"]})).unwrap_err();
            assert_eq!(err.status, 409);
            assert!(
                err.message.contains("Connect Google") || err.message.contains("connect Google"),
                "{}",
                err.message
            );
            assert!(h.writes().is_empty());

            let out = run(&h, "email.archive", &json!({"messageIds": ["c1"]})).unwrap();
            assert_eq!(out["data"]["ok"], false);
            assert_eq!(out["data"]["code"], "mail-connection-missing");
            assert!(h.writes().is_empty());
        }
    }

    #[test]
    fn google_account_with_email_grant_off_is_refused_before_any_card() {
        let mut h = FakeHost::google();
        h.grants = json!({"acc-g1": {"email": false, "calendar": true}});
        let err = prepare(&h, "email.markRead", &json!({"messageIds": ["c1"], "read": true}))
            .unwrap_err();
        assert_eq!(err.status, 409);
        assert!(err.message.contains("disabled"), "{}", err.message);
        assert!(h.writes().is_empty());

        let out =
            run(&h, "email.markRead", &json!({"messageIds": ["c1"], "read": true})).unwrap();
        assert_eq!(out["data"]["ok"], false);
        assert_eq!(out["data"]["code"], "mail-connection-missing");
        assert!(h.writes().is_empty());
    }

    #[test]
    fn mark_read_and_unread_toggle_unread_label() {
        let h = FakeHost::google();
        let read_out =
            run(&h, "email.markRead", &json!({"messageIds": ["c1"], "read": true})).unwrap();
        assert_eq!(read_out["data"]["ok"], true);
        assert_eq!(read_out["data"]["changed"][0]["after"], "Read");
        assert_eq!(h.writes()[0].1["removeLabelIds"], json!(["UNREAD"]));

        let h2 = FakeHost::google();
        let unread_out = run(
            &h2,
            "email.markRead",
            &json!({"messageIds": ["c1"], "read": false}),
        )
        .unwrap();
        assert_eq!(unread_out["data"]["ok"], true);
        assert_eq!(unread_out["data"]["changed"][0]["after"], "Unread");
        assert_eq!(h2.writes()[0].1["addLabelIds"], json!(["UNREAD"]));
    }

    #[test]
    fn label_refuses_reserved_system_labels_like_trash_and_spam_before_any_card() {
        let mut h = FakeHost::google();
        h.labels = json!([
            {"id": "TRASH", "name": "TRASH", "type": "system"},
            {"id": "SPAM", "name": "SPAM", "type": "system"},
            {"id": "STARRED", "name": "STARRED", "type": "system"}
        ]);
        for forbidden in ["Trash", "TRASH", "Spam", "INBOX", "CATEGORY_PROMOTIONS"] {
            let err = prepare(
                &h,
                "email.label",
                &json!({"messageIds": ["c1"], "label": forbidden}),
            )
            .unwrap_err();
            assert_eq!(err.status, 409, "{forbidden}");
            assert!(h.writes().is_empty(), "{forbidden} must not write");

            let out = run(
                &h,
                "email.label",
                &json!({"messageIds": ["c1"], "label": forbidden}),
            )
            .unwrap();
            assert_eq!(out["data"]["ok"], false, "{forbidden}");
            assert!(h.writes().is_empty(), "{forbidden} must not write");
        }
        // Safe system labels (STARRED) are still allowed.
        let ok = run(
            &h,
            "email.label",
            &json!({"messageIds": ["c1"], "label": "STARRED"}),
        )
        .unwrap();
        assert_eq!(ok["data"]["ok"], true);
        assert_eq!(ok["data"]["labelId"], "STARRED");
    }

    #[test]
    fn partial_trash_reports_already_moved_messages_and_enforces_ten_message_cap() {
        let mut h = FakeHost::google();
        h.write_reply = json!({"result": "partial", "trashedIds": ["gm-1"]});
        let out = run(&h, "email.trash", &json!({"messageIds": ["c1", "c2"]})).unwrap();
        assert_eq!(out["data"]["ok"], false);
        assert_eq!(out["data"]["code"], "mail-action-failed");
        assert_eq!(out["data"]["count"], 1);
        assert_eq!(out["data"]["changed"].as_array().unwrap().len(), 1);
        assert!(out["data"]["message"]
            .as_str()
            .unwrap()
            .contains("1 of 2"));

        let eleven: Vec<String> = (1..=11).map(|i| format!("c{i}")).collect();
        let err = prepare(&h, "email.trash", &json!({"messageIds": eleven})).unwrap_err();
        assert_eq!(err.status, 400);
    }
}
