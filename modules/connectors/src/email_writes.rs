//! `email.draftReply` and `email.sendReply`. The model supplies only the cached message id and
//! the body. The recipient, subject and thread come from the signed-in person's own cached
//! message, so a reply can never be addressed anywhere else. The host holds the credentials and
//! makes the one call. Mail text appears only in the params of that call and in the card.
use crate::{grants, kv, Error, Result};
use moss_module_sdk::{Client, Host};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

const GONE: &str = "That message isn't in your inbox anymore — it may have been removed.";
const UNSUPPORTED: &str = "Replies aren't supported for this account yet.";
const NO_SCOPE: &str =
    "Your Google connection doesn't have send permission yet — reconnect in Settings to grant it.";
const DISABLED: &str = "Email access is disabled for this account in Settings.";
const NO_THREAD: &str = "Couldn't find the original conversation to reply to.";
const CONNECT: &str = "Connect Google in Settings first.";
const REFRESH: &str = "Couldn't refresh your Google access — reconnect in Settings.";
const FAILED: &str = "Couldn't send your reply right now — try again.";
const DRAFT_FAILED: &str = "Couldn't save your draft right now — try again.";
const CHANGED: &str = "The reply changed after it was shown. Review it again before sending.";
const COMPOSE_CHANGED: &str =
    "The email changed after it was shown. Review it again before sending.";
const NOT_GOOGLE_COMPOSE: &str =
    "Composing, forwarding, and replying all require a connected Google account — connect Google in Settings.";
const NO_OTHER_RECIPIENTS: &str = "Couldn't find any other recipients to reply to.";
const PROFILE_FAILED: &str = "Couldn't read your Gmail address right now — try again.";
const RAW_FAILED: &str = "Couldn't read the original email to forward right now — try again.";
const RAW_TOO_LARGE: &str = "That email is too large to forward right now.";
const SEND_NEW_FAILED: &str = "Couldn't send your email right now — try again.";
const FORWARD_FAILED: &str = "Couldn't forward that email right now — try again.";
const GMAIL_MODIFY_SCOPE: &str = "https://www.googleapis.com/auth/gmail.modify";
const BODY_MAX: usize = 100_000;
const SUBJECT_MAX: usize = 500;
const RECIPIENTS_MAX: usize = 20;

struct Reply {
    account: String,
    google: bool,
    to_header: String,
    to_address: String,
    subject: String,
    thread: String,
    in_reply_to: String,
    references: Vec<String>,
    body: String,
}

fn clean(value: &str) -> String {
    value.replace(['\r', '\n'], " ").trim().to_string()
}

/// The bare address of a sender such as `Ann <ann@example.com>`.
fn address(sender: &str) -> String {
    let inner = match (sender.rfind('<'), sender.rfind('>')) {
        (Some(open), Some(close)) if open < close => &sender[open + 1..close],
        _ => sender,
    };
    inner.trim().to_string()
}

fn bracket(id: &str) -> String {
    format!(
        "<{}>",
        id.trim().trim_start_matches('<').trim_end_matches('>')
    )
}

fn derive(
    host: &impl Host,
    cache_id: &str,
    body: &str,
) -> Result<std::result::Result<Reply, &'static str>> {
    let found = Client(host).api("email", "replyContext", json!({"cacheMessageId":cache_id}))?;
    let sender = clean(found["sender"].as_str().unwrap_or(""));
    if found.is_null() || address(&sender).is_empty() {
        return Ok(Err(GONE));
    }
    let account_id = found["accountId"].as_str().unwrap_or("").to_string();
    let setup = kv(host, "get", "connectors.context-setup", json!({}))?;
    let account = setup["accounts"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|a| a["id"] == account_id.as_str());
    let Some(account) = account.filter(|a| a["status"] == "active") else {
        return Ok(Err(GONE));
    };
    let google = match account["providerType"].as_str() {
        Some("google") => true,
        Some("imap") => false,
        _ => return Ok(Err(UNSUPPORTED)),
    };
    if google {
        let scoped = account["scopes"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|s| s.as_str() == Some("https://www.googleapis.com/auth/gmail.modify"));
        if !scoped {
            return Ok(Err(NO_SCOPE));
        }
    }
    if !grants::is_granted(&setup["grants"][account_id.as_str()], "email") {
        return Ok(Err(DISABLED));
    }
    let references: Vec<String> = found["references"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| r.as_str().map(clean))
        .filter(|r| !r.is_empty())
        .collect();
    let message_id = clean(found["messageId"].as_str().unwrap_or(""));
    let thread = if google {
        clean(found["threadId"].as_str().unwrap_or(""))
    } else {
        references
            .first()
            .cloned()
            .unwrap_or_else(|| message_id.clone())
    };
    if google && thread.is_empty() || !google && message_id.is_empty() {
        return Ok(Err(NO_THREAD));
    }
    let original = clean(found["subject"].as_str().unwrap_or(""));
    let subject = if original.to_ascii_lowercase().starts_with("re:") {
        original
    } else {
        format!("Re: {original}")
    };
    Ok(Ok(Reply {
        account: account_id,
        google,
        to_address: address(&sender),
        to_header: sender,
        subject,
        thread,
        in_reply_to: message_id,
        references,
        body: body.to_string(),
    }))
}

/// The version of exactly what will be sent. The approval stores it and the send must match it.
fn version(reply: &Reply) -> String {
    let mut hash = Sha256::new();
    for part in [
        &reply.to_address,
        &reply.subject,
        &reply.thread,
        &reply.body,
    ] {
        hash.update(part.as_bytes());
        hash.update([0]);
    }
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | (*b as u32) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

pub(crate) fn subject_header(subject: &str) -> String {
    if subject.is_ascii() {
        subject.to_string()
    } else {
        format!("=?UTF-8?B?{}?=", base64(subject.as_bytes()))
    }
}

/// Plain text UTF-8 with CRLF line ends. The host adds the sender header for IMAP and Gmail
/// adds its own.
fn mime(reply: &Reply) -> String {
    let mut head = vec![
        format!("To: {}", reply.to_header),
        format!("Subject: {}", subject_header(&reply.subject)),
    ];
    if !reply.in_reply_to.is_empty() {
        head.push(format!("In-Reply-To: {}", bracket(&reply.in_reply_to)));
        let mut chain: Vec<String> = reply.references.iter().map(|r| bracket(r)).collect();
        chain.push(bracket(&reply.in_reply_to));
        head.push(format!("References: {}", chain.join(" ")));
    }
    head.push("MIME-Version: 1.0".into());
    head.push("Content-Type: text/plain; charset=UTF-8".into());
    head.push("Content-Transfer-Encoding: 8bit".into());
    let body = reply
        .body
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n");
    format!("{}\r\n\r\n{}", head.join("\r\n"), body)
}

fn outcome(ok: bool, mode: &str, message: Option<&str>) -> Value {
    let mut data = json!({"ok":ok,"mode":mode});
    if let Some(message) = message {
        data["message"] = json!(message);
    }
    json!({"data":data})
}

fn input(parameters: &Value) -> std::result::Result<(&str, &str), Error> {
    let id = parameters["cacheMessageId"].as_str().unwrap_or("").trim();
    let body = parameters["body"].as_str().unwrap_or("");
    if id.is_empty() {
        return Err(Error::new(400, "cacheMessageId is required"));
    }
    if body.trim().is_empty() || body.len() > BODY_MAX {
        return Err(Error::new(
            400,
            "A reply body is required and must be under 100,000 characters",
        ));
    }
    Ok((id, body))
}

/// The card shown before a send. It never grants approval.
pub fn prepare(host: &impl Host, parameters: &Value) -> Result<Value> {
    let (id, body) = input(parameters)?;
    match derive(host, id, body)? {
        Ok(reply) => Ok(json!({
            "title": "Send this reply?",
            "content": "user_authored",
            "target": reply.to_address,
            "fields": [
                {"label":"To","value":reply.to_header},
                {"label":"Subject","value":reply.subject},
                {"label":"Reply","value":reply.body},
            ],
            "version": version(&reply),
        })),
        Err(message) => Err(Error::new(409, message)),
    }
}

/// `send` needs the version the person approved. A draft never sends, so it needs none.
pub fn run(
    host: &impl Host,
    send: bool,
    parameters: &Value,
    approved: Option<&str>,
) -> Result<Value> {
    let mode = if send { "sent" } else { "drafted" };
    let (id, body) = input(parameters)?;
    let reply = match derive(host, id, body)? {
        Ok(reply) => reply,
        Err(message) => return Ok(outcome(false, mode, Some(message))),
    };
    if send && approved != Some(version(&reply).as_str()) {
        return Ok(outcome(false, mode, Some(CHANGED)));
    }
    let text = mime(&reply);
    let (resource, params) = match (reply.google, send) {
        (true, true) => (
            "connectors.write-gmail-send",
            json!({"accountId":reply.account,"mime":text,"threadId":reply.thread}),
        ),
        (true, false) => (
            "connectors.write-gmail-draft",
            json!({"accountId":reply.account,"mime":text,"threadId":reply.thread}),
        ),
        (false, true) => (
            "connectors.write-imap-send",
            json!({"accountId":reply.account,"mime":text,"to":reply.to_address}),
        ),
        (false, false) => (
            "connectors.write-imap-draft",
            json!({"accountId":reply.account,"mime":text}),
        ),
    };
    let wrote = kv(host, "set", resource, params)?;
    Ok(match wrote["result"].as_str() {
        Some("ok") => outcome(true, mode, None),
        Some("inactive") => outcome(false, mode, Some(if reply.google { CONNECT } else { GONE })),
        Some("auth_failed") if reply.google => outcome(false, mode, Some(REFRESH)),
        _ => outcome(false, mode, Some(if send { FAILED } else { DRAFT_FAILED })),
    })
}

// ---- P5: Gmail compose (`email.sendNew`, `email.draftNew`, `email.replyAll`, `email.forward`) ----

fn compose_err(mode: &str, code: &str, message: &str) -> Value {
    json!({
        "data": {
            "ok": false,
            "mode": mode,
            "code": code,
            "message": message,
        }
    })
}

fn valid_bare_email(addr: &str) -> bool {
    let mut parts = addr.split('@');
    let Some(local) = parts.next() else {
        return false;
    };
    let Some(domain) = parts.next() else {
        return false;
    };
    if parts.next().is_some() {
        return false;
    }
    !local.is_empty()
        && !domain.is_empty()
        && domain.contains('.')
        && !addr.chars().any(char::is_whitespace)
}

fn reject_bcc(parameters: &Value) -> std::result::Result<(), Error> {
    if let Some(bcc) = parameters.get("bcc") {
        if !bcc.is_null() {
            return Err(Error::new(400, "Bcc is not supported"));
        }
    }
    Ok(())
}

fn parse_recipient_list(
    parameters: &Value,
    field: &str,
    required: bool,
) -> std::result::Result<Vec<String>, Error> {
    let Some(raw) = parameters.get(field) else {
        if required {
            return Err(Error::new(400, format!("{field} is required")));
        }
        return Ok(Vec::new());
    };
    if raw.is_null() && !required {
        return Ok(Vec::new());
    }
    let Some(items) = raw.as_array() else {
        return Err(Error::new(400, format!("{field} must be a list of email addresses")));
    };
    let mut out = Vec::new();
    let mut seen = Vec::new();
    for item in items {
        let Some(raw_str) = item.as_str() else {
            return Err(Error::new(400, format!("Each {field} entry must be an email address")));
        };
        if raw_str.contains(['\r', '\n', ',', ';']) {
            return Err(Error::new(
                400,
                format!("Each {field} entry must be a single email address"),
            ));
        }
        let cleaned = raw_str.trim().to_string();
        let bare = address(&cleaned);
        if cleaned.is_empty() || !valid_bare_email(&bare) {
            return Err(Error::new(
                400,
                format!("Invalid email address in {field}"),
            ));
        }
        let key = bare.to_ascii_lowercase();
        if !seen.contains(&key) {
            seen.push(key);
            out.push(cleaned);
        }
    }
    if required && out.is_empty() {
        return Err(Error::new(400, format!("At least one {field} address is required")));
    }
    if out.len() > RECIPIENTS_MAX {
        return Err(Error::new(
            400,
            format!("At most {RECIPIENTS_MAX} {field} recipients are allowed"),
        ));
    }
    Ok(out)
}

fn parse_to_cc(parameters: &Value) -> std::result::Result<(Vec<String>, Vec<String>), Error> {
    reject_bcc(parameters)?;
    let to = parse_recipient_list(parameters, "to", true)?;
    let to_keys: Vec<String> = to
        .iter()
        .map(|a| address(a).to_ascii_lowercase())
        .collect();
    let cc: Vec<String> = parse_recipient_list(parameters, "cc", false)?
        .into_iter()
        .filter(|a| !to_keys.contains(&address(a).to_ascii_lowercase()))
        .collect();
    Ok((to, cc))
}

fn parse_subject(parameters: &Value) -> std::result::Result<String, Error> {
    let subject = clean(parameters["subject"].as_str().unwrap_or(""));
    if subject.is_empty() || subject.len() > SUBJECT_MAX {
        return Err(Error::new(
            400,
            "A subject is required and must be under 500 characters",
        ));
    }
    Ok(subject)
}

fn parse_body(parameters: &Value) -> std::result::Result<String, Error> {
    let body = parameters["body"].as_str().unwrap_or("");
    if body.trim().is_empty() || body.len() > BODY_MAX {
        return Err(Error::new(
            400,
            "A message body is required and must be under 100,000 characters",
        ));
    }
    Ok(body.to_string())
}

fn parse_note(parameters: &Value) -> std::result::Result<String, Error> {
    let note = parameters["note"].as_str().unwrap_or("");
    if note.len() > BODY_MAX {
        return Err(Error::new(
            400,
            "A forward note must be under 100,000 characters",
        ));
    }
    Ok(note.to_string())
}

fn parse_cache_id(parameters: &Value) -> std::result::Result<String, Error> {
    let id = parameters["cacheMessageId"].as_str().unwrap_or("").trim();
    if id.is_empty() {
        return Err(Error::new(400, "cacheMessageId is required"));
    }
    Ok(id.to_string())
}

fn check_google_account(
    setup: &Value,
    account: Option<&Value>,
) -> std::result::Result<String, (&'static str, &'static str)> {
    let Some(account) = account.filter(|a| a["status"] == "active") else {
        return Err(("mail-connection-missing", NOT_GOOGLE_COMPOSE));
    };
    if account["providerType"].as_str() != Some("google")
        && account["providerId"].as_str() != Some("google")
    {
        return Err(("mail-connection-missing", NOT_GOOGLE_COMPOSE));
    }
    let scoped = account["scopes"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|s| s.as_str() == Some(GMAIL_MODIFY_SCOPE));
    if !scoped {
        return Err(("mail-connection-missing", NO_SCOPE));
    }
    let id = account["id"].as_str().unwrap_or("").to_string();
    if id.is_empty() {
        return Err(("mail-connection-missing", NOT_GOOGLE_COMPOSE));
    }
    if !grants::is_granted(&setup["grants"][id.as_str()], "email") {
        return Err(("mail-connection-missing", DISABLED));
    }
    Ok(id)
}

/// Row 1 for `email.sendNew` and `email.draftNew`: finds the person's first active Google account
/// with `gmail.modify` scope and Email enabled. Refuses generic IMAP / app-password accounts.
fn active_google_mail_account(
    host: &impl Host,
) -> Result<std::result::Result<String, (&'static str, &'static str)>> {
    let setup = kv(host, "get", "connectors.context-setup", json!({}))?;
    let mut first_error = None;
    for account in setup["accounts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|a| {
            a["status"] == "active"
                && (a["providerType"].as_str() == Some("google")
                    || a["providerId"].as_str() == Some("google"))
        })
    {
        match check_google_account(&setup, Some(account)) {
            Ok(id) => return Ok(Ok(id)),
            Err(err) => {
                if first_error.is_none() {
                    first_error = Some(err);
                }
            }
        }
    }
    Ok(Err(first_error.unwrap_or((
        "mail-connection-missing",
        NOT_GOOGLE_COMPOSE,
    ))))
}

struct SavedGoogleMessage {
    account_id: String,
    external_id: String,
    sender: String,
    recipients: Vec<String>,
    subject: String,
    received_at: String,
    thread_id: String,
    message_id: String,
    references: Vec<String>,
}

/// Row 1 for `email.replyAll` and `email.forward`: resolves the cached message and enforces
/// an active Google account with `gmail.modify` and Email enabled.
fn saved_google_message(
    host: &impl Host,
    cache_id: &str,
) -> Result<std::result::Result<SavedGoogleMessage, (&'static str, &'static str)>> {
    let found = Client(host).api("email", "replyContext", json!({"cacheMessageId": cache_id}))?;
    if found.is_null() {
        return Ok(Err(("email-message-not-found", GONE)));
    }
    let account_id = found["accountId"].as_str().unwrap_or("");
    let setup = kv(host, "get", "connectors.context-setup", json!({}))?;
    let account = setup["accounts"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|a| a["id"].as_str() == Some(account_id));
    let verified_account = match check_google_account(&setup, account) {
        Ok(id) => id,
        Err(err) => return Ok(Err(err)),
    };
    let external_id = clean(found["externalId"].as_str().unwrap_or(""));
    let sender = clean(found["sender"].as_str().unwrap_or(""));
    let mut recipients = Vec::new();
    for key in ["recipients", "to", "cc"] {
        for item in found[key].as_array().into_iter().flatten() {
            if let Some(raw) = item.as_str() {
                let c = clean(raw);
                if !c.is_empty() {
                    recipients.push(c);
                }
            }
        }
    }
    let references: Vec<String> = found["references"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| r.as_str().map(clean))
        .filter(|r| !r.is_empty())
        .collect();
    Ok(Ok(SavedGoogleMessage {
        account_id: verified_account,
        external_id,
        sender,
        recipients,
        subject: clean(found["subject"].as_str().unwrap_or("")),
        received_at: clean(found["receivedAt"].as_str().unwrap_or("")),
        thread_id: clean(found["threadId"].as_str().unwrap_or("")),
        message_id: clean(found["messageId"].as_str().unwrap_or("")),
        references,
    }))
}

fn own_gmail_address(
    host: &impl Host,
    account_id: &str,
) -> Result<std::result::Result<String, (&'static str, &'static str)>> {
    let reply = kv(
        host,
        "get",
        "connectors.write-gmail-profile",
        json!({"accountId": account_id}),
    )?;
    Ok(match reply["result"].as_str() {
        Some("ok") => {
            let email = clean(reply["emailAddress"].as_str().unwrap_or(""));
            if email.is_empty() {
                Err(("mail-send-failed", PROFILE_FAILED))
            } else {
                Ok(email)
            }
        }
        Some("inactive") => Err(("mail-connection-missing", CONNECT)),
        Some("auth_failed") => Err(("mail-connection-missing", REFRESH)),
        _ => Err(("mail-send-failed", PROFILE_FAILED)),
    })
}

fn base64url_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | (*b as u32) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

fn base64_decode_any(input: &str) -> Option<Vec<u8>> {
    let mut vals = Vec::with_capacity(input.len());
    for b in input.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b'\r' | b'\n' | b' ' | b'\t' => continue,
            _ => return None,
        };
        vals.push(v);
    }
    let mut out = Vec::with_capacity(vals.len() * 3 / 4);
    for chunk in vals.chunks(4) {
        if chunk.len() < 2 {
            return None;
        }
        let b0 = (chunk[0] << 2) | (chunk[1] >> 4);
        out.push(b0);
        if chunk.len() >= 3 {
            let b1 = (chunk[1] << 4) | (chunk[2] >> 2);
            out.push(b1);
        }
        if chunk.len() == 4 {
            let b2 = (chunk[2] << 6) | chunk[3];
            out.push(b2);
        }
    }
    Some(out)
}

fn fetch_raw_message(
    host: &impl Host,
    account_id: &str,
    external_id: &str,
) -> Result<std::result::Result<Vec<u8>, (&'static str, &'static str)>> {
    if external_id.is_empty() {
        return Ok(Err(("email-message-not-found", GONE)));
    }
    let reply = kv(
        host,
        "get",
        "connectors.write-gmail-get-raw",
        json!({"accountId": account_id, "messageId": external_id}),
    )?;
    Ok(match reply["result"].as_str() {
        Some("ok") => {
            if let Some(encoded) = reply["rawBase64"].as_str().filter(|s| !s.is_empty()) {
                match base64_decode_any(encoded) {
                    Some(bytes) if !bytes.is_empty() => Ok(bytes),
                    _ => Err(("mail-send-failed", RAW_FAILED)),
                }
            } else if let Some(raw) = reply["raw"].as_str().filter(|s| !s.is_empty()) {
                Ok(raw.as_bytes().to_vec())
            } else {
                Err(("mail-send-failed", RAW_FAILED))
            }
        }
        Some("gone") => Err(("email-message-not-found", GONE)),
        Some("too_large") => Err(("mail-send-failed", RAW_TOO_LARGE)),
        Some("inactive") => Err(("mail-connection-missing", CONNECT)),
        Some("auth_failed") => Err(("mail-connection-missing", REFRESH)),
        _ => Err(("mail-send-failed", RAW_FAILED)),
    })
}

fn sha256_hex(parts: &[&str]) -> String {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update(part.as_bytes());
        hash.update([0]);
    }
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn sha256_bytes_hex(bytes: &[u8]) -> String {
    let mut hash = Sha256::new();
    hash.update(bytes);
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn crlf(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n")
}

fn compose_plain_mime(
    to: &[String],
    cc: &[String],
    subject: &str,
    in_reply_to: Option<&str>,
    references: &[String],
    body: &str,
) -> String {
    let mut head = vec![format!("To: {}", to.join(", "))];
    if !cc.is_empty() {
        head.push(format!("Cc: {}", cc.join(", ")));
    }
    head.push(format!("Subject: {}", subject_header(subject)));
    if let Some(reply_id) = in_reply_to.filter(|id| !id.is_empty()) {
        head.push(format!("In-Reply-To: {}", bracket(reply_id)));
        let mut chain: Vec<String> = references.iter().map(|r| bracket(r)).collect();
        chain.push(bracket(reply_id));
        head.push(format!("References: {}", chain.join(" ")));
    }
    head.push("MIME-Version: 1.0".into());
    head.push("Content-Type: text/plain; charset=UTF-8".into());
    head.push("Content-Transfer-Encoding: 8bit".into());
    format!("{}\r\n\r\n{}", head.join("\r\n"), crlf(body))
}

/// Builds the forwarded `multipart/mixed` message as raw bytes so non-UTF-8 8-bit originals
/// are embedded verbatim as `message/rfc822` without lossy UTF-8 conversion.
fn compose_forward_mime_bytes(
    to: &[String],
    cc: &[String],
    subject: &str,
    note: &str,
    raw_original: &[u8],
) -> Vec<u8> {
    let raw_hash = sha256_bytes_hex(raw_original);
    let tag = &sha256_hex(&[note, &raw_hash])[..16];
    let boundary = format!("moss-fwd-{tag}");
    let mut head = vec![format!("To: {}", to.join(", "))];
    if !cc.is_empty() {
        head.push(format!("Cc: {}", cc.join(", ")));
    }
    head.push(format!("Subject: {}", subject_header(subject)));
    head.push("MIME-Version: 1.0".into());
    head.push(format!(
        "Content-Type: multipart/mixed; boundary=\"{boundary}\""
    ));
    let mut out = Vec::with_capacity(raw_original.len() + note.len() + 512);
    out.extend_from_slice(head.join("\r\n").as_bytes());
    out.extend_from_slice(b"\r\n\r\n--");
    out.extend_from_slice(boundary.as_bytes());
    out.extend_from_slice(
        b"\r\nContent-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: 8bit\r\n\r\n",
    );
    out.extend_from_slice(crlf(note).as_bytes());
    out.extend_from_slice(b"\r\n--");
    out.extend_from_slice(boundary.as_bytes());
    out.extend_from_slice(
        b"\r\nContent-Type: message/rfc822\r\nContent-Disposition: attachment; filename=\"forwarded-message.eml\"\r\n\r\n",
    );
    out.extend_from_slice(raw_original);
    out.extend_from_slice(b"\r\n--");
    out.extend_from_slice(boundary.as_bytes());
    out.extend_from_slice(b"--\r\n");
    out
}

fn split_headers_and_body(raw: &[u8]) -> (&[u8], &[u8]) {
    if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
        (&raw[..pos], &raw[pos + 4..])
    } else if let Some(pos) = raw.windows(2).position(|w| w == b"\n\n") {
        (&raw[..pos], &raw[pos + 2..])
    } else {
        (raw, &[])
    }
}

fn unfold_headers(header_bytes: &[u8]) -> Vec<(String, String)> {
    let text = String::from_utf8_lossy(header_bytes);
    let mut headers: Vec<(String, String)> = Vec::new();
    for line in text.split('\n') {
        let line = line.trim_end_matches('\r');
        if line.starts_with([' ', '\t']) {
            if let Some(last) = headers.last_mut() {
                last.1.push(' ');
                last.1.push_str(line.trim());
            }
        } else if let Some((k, v)) = line.split_once(':') {
            headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
        }
    }
    headers
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((h << 4) | l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn decode_rfc2047(input: &str) -> String {
    let mut out = String::new();
    let mut rest = input;
    while let Some(start) = rest.find("=?") {
        let before = &rest[..start];
        if !before.trim().is_empty() || out.is_empty() {
            out.push_str(before);
        }
        let after_start = &rest[start + 2..];
        let Some(end) = after_start.find("?=") else {
            out.push_str(&rest[start..]);
            return out;
        };
        let token = &after_start[..end];
        let mut parts = token.splitn(3, '?');
        let (_charset, enc, payload) = (parts.next(), parts.next(), parts.next());
        let decoded = match (enc.map(|e| e.to_ascii_uppercase()).as_deref(), payload) {
            (Some("B"), Some(p)) => base64_decode_any(p)
                .map(|b| String::from_utf8_lossy(&b).into_owned()),
            (Some("Q"), Some(p)) => {
                let bytes = p.as_bytes();
                let mut buf = Vec::with_capacity(bytes.len());
                let mut i = 0;
                while i < bytes.len() {
                    if bytes[i] == b'_' {
                        buf.push(b' ');
                        i += 1;
                    } else if bytes[i] == b'=' && i + 2 < bytes.len() {
                        if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                            buf.push((h << 4) | l);
                            i += 3;
                            continue;
                        }
                        buf.push(bytes[i]);
                        i += 1;
                    } else {
                        buf.push(bytes[i]);
                        i += 1;
                    }
                }
                Some(String::from_utf8_lossy(&buf).into_owned())
            }
            _ => None,
        };
        match decoded {
            Some(text) => out.push_str(&text),
            None => out.push_str(&rest[start..start + 2 + end + 2]),
        }
        rest = &after_start[end + 2..];
    }
    out.push_str(rest);
    out
}

/// Parses `; key=val` MIME header parameters, respecting quoted strings.
fn mime_params(header_value: &str) -> Vec<(String, String)> {
    let mut params = Vec::new();
    let mut segments = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut escaped = false;
    for ch in header_value.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' && in_quotes {
            escaped = true;
            continue;
        }
        if ch == '"' {
            in_quotes = !in_quotes;
            current.push(ch);
            continue;
        }
        if ch == ';' && !in_quotes {
            segments.push(std::mem::take(&mut current));
            continue;
        }
        current.push(ch);
    }
    segments.push(current);

    for seg in segments.into_iter().skip(1) {
        if let Some((k, v)) = seg.split_once('=') {
            let key = k.trim().to_ascii_lowercase();
            let raw_val = v.trim();
            let val = if raw_val.starts_with('"') && raw_val.ends_with('"') && raw_val.len() >= 2 {
                raw_val[1..raw_val.len() - 1].to_string()
            } else {
                raw_val.to_string()
            };
            params.push((key, val));
        }
    }
    params
}

/// Resolves a MIME parameter such as `filename` or `name`, supporting RFC 5987 (`key*=`),
/// RFC 2231 continuations (`key*0*=`, `key*1=`), and RFC 2047 encoded-words (`=?UTF-8?B?...?=`).
fn resolve_mime_param(params: &[(String, String)], base: &str) -> Option<String> {
    let ext_key = format!("{base}*");
    if let Some((_, val)) = params.iter().find(|(k, _)| k == &ext_key) {
        let stripped = val.splitn(3, '\'').nth(2).unwrap_or(val);
        let decoded = clean(&percent_decode(stripped));
        if !decoded.is_empty() {
            return Some(decoded);
        }
    }
    let prefix = format!("{base}*");
    let mut sections: Vec<(usize, bool, &str)> = Vec::new();
    for (k, v) in params {
        if let Some(rest) = k.strip_prefix(&prefix) {
            if rest.is_empty() {
                continue;
            }
            let (num_str, encoded) = match rest.strip_suffix('*') {
                Some(n) => (n, true),
                None => (rest, false),
            };
            if let Ok(idx) = num_str.parse::<usize>() {
                sections.push((idx, encoded, v.as_str()));
            }
        }
    }
    if !sections.is_empty() {
        sections.sort_by_key(|(idx, _, _)| *idx);
        let mut combined = String::new();
        for (i, (_, encoded, val)) in sections.into_iter().enumerate() {
            if encoded {
                let piece = if i == 0 {
                    val.splitn(3, '\'').nth(2).unwrap_or(val)
                } else {
                    val
                };
                combined.push_str(&percent_decode(piece));
            } else {
                combined.push_str(val);
            }
        }
        let cleaned = clean(&decode_rfc2047(&combined));
        if !cleaned.is_empty() {
            return Some(cleaned);
        }
    }
    if let Some((_, val)) = params.iter().find(|(k, _)| k == base) {
        let decoded = clean(&decode_rfc2047(val));
        if !decoded.is_empty() {
            return Some(decoded);
        }
    }
    None
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Walks MIME part headers ONLY (never message body text) to list attachment filenames.
/// Supports folded headers, `filename=`, `filename*=`, `filename*0*=`, `Content-Type` `name=`,
/// and RFC 2047 encoded-words.
fn extract_attachment_names(raw: &[u8]) -> Vec<String> {
    fn walk(part: &[u8], depth: usize, names: &mut Vec<String>) {
        if depth > 8 {
            return;
        }
        let (header_bytes, body_bytes) = split_headers_and_body(part);
        let headers = unfold_headers(header_bytes);
        let content_type = headers
            .iter()
            .find(|(k, _)| k == "content-type")
            .map(|(_, v)| v.as_str())
            .unwrap_or("");
        let content_disp = headers
            .iter()
            .find(|(k, _)| k == "content-disposition")
            .map(|(_, v)| v.as_str())
            .unwrap_or("");

        let ct_lower = content_type
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let ct_params = mime_params(content_type);
        let cd_params = mime_params(content_disp);

        if ct_lower.starts_with("multipart/") {
            if let Some((_, boundary)) = ct_params.iter().find(|(k, _)| k == "boundary") {
                if !boundary.is_empty() {
                    let marker = format!("--{boundary}");
                    let marker_bytes = marker.as_bytes();
                    let mut rest = body_bytes;
                    while let Some(pos) = find_bytes(rest, marker_bytes) {
                        let after = &rest[pos + marker_bytes.len()..];
                        if after.starts_with(b"--") {
                            break;
                        }
                        let after = after
                            .strip_prefix(b"\r\n")
                            .or_else(|| after.strip_prefix(b"\n"))
                            .unwrap_or(after);
                        let next_pos = find_bytes(after, marker_bytes).unwrap_or(after.len());
                        let child = &after[..next_pos];
                        let child = child
                            .strip_suffix(b"\r\n")
                            .or_else(|| child.strip_suffix(b"\n"))
                            .unwrap_or(child);
                        walk(child, depth + 1, names);
                        rest = &after[next_pos..];
                    }
                }
            }
            return;
        }

        let filename = resolve_mime_param(&cd_params, "filename")
            .or_else(|| resolve_mime_param(&ct_params, "name"));
        if let Some(name) = filename {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }

    let mut names = Vec::new();
    walk(raw, 0, &mut names);
    names
}

enum MimePayload {
    Text(String),
    Bytes(Vec<u8>),
}

struct PreparedCompose {
    account_id: String,
    title: &'static str,
    fields: Vec<Value>,
    content: Option<String>,
    version: String,
    mime: MimePayload,
    thread_id: Option<String>,
    draft: bool,
    mode: &'static str,
    fail_msg: &'static str,
}

fn build_compose(
    host: &impl Host,
    tool: &str,
    parameters: &Value,
) -> Result<std::result::Result<PreparedCompose, (&'static str, &'static str)>> {
    match tool {
        "email.sendNew" | "email.draftNew" => {
            let (to, cc) = parse_to_cc(parameters)?;
            let subject = parse_subject(parameters)?;
            let body = parse_body(parameters)?;
            let account_id = match active_google_mail_account(host)? {
                Ok(id) => id,
                Err(err) => return Ok(Err(err)),
            };
            let to_header = to.join(", ");
            let cc_header = cc.join(", ");
            let version = sha256_hex(&[tool, &account_id, &to_header, &cc_header, &subject, &body]);
            let mut fields = vec![json!({"label": "To", "value": to_header})];
            if !cc_header.is_empty() {
                fields.push(json!({"label": "Cc", "value": cc_header}));
            }
            fields.push(json!({"label": "Subject", "value": subject}));
            let draft = tool == "email.draftNew";
            Ok(Ok(PreparedCompose {
                account_id,
                title: if draft {
                    "Save this draft?"
                } else {
                    "Send this email?"
                },
                fields,
                content: Some(body.clone()),
                version,
                mime: MimePayload::Text(compose_plain_mime(&to, &cc, &subject, None, &[], &body)),
                thread_id: None,
                draft,
                mode: if draft { "drafted" } else { "sent" },
                fail_msg: if draft { DRAFT_FAILED } else { SEND_NEW_FAILED },
            }))
        }
        "email.replyAll" => {
            let cache_id = parse_cache_id(parameters)?;
            let body = parse_body(parameters)?;
            let saved = match saved_google_message(host, &cache_id)? {
                Ok(msg) => msg,
                Err(err) => return Ok(Err(err)),
            };
            if saved.thread_id.is_empty() {
                return Ok(Err(("mail-send-failed", NO_THREAD)));
            }
            let self_email = match own_gmail_address(host, &saved.account_id)? {
                Ok(addr) => addr,
                Err(err) => return Ok(Err(err)),
            };
            let self_lower = address(&self_email).to_ascii_lowercase();
            let mut seen = vec![self_lower];
            let mut to = Vec::new();
            let mut cc = Vec::new();

            let sender_bare = address(&saved.sender).to_ascii_lowercase();
            if !sender_bare.is_empty() && !seen.contains(&sender_bare) {
                seen.push(sender_bare);
                to.push(saved.sender.clone());
            }
            for recipient in &saved.recipients {
                let bare = address(recipient).to_ascii_lowercase();
                if bare.is_empty() || !valid_bare_email(&bare) || seen.contains(&bare) {
                    continue;
                }
                seen.push(bare);
                if to.is_empty() {
                    to.push(recipient.clone());
                } else {
                    cc.push(recipient.clone());
                }
            }
            if to.is_empty() {
                return Ok(Err(("mail-send-failed", NO_OTHER_RECIPIENTS)));
            }
            let subject = if saved.subject.to_ascii_lowercase().starts_with("re:") {
                saved.subject.clone()
            } else {
                format!("Re: {}", saved.subject)
            };
            let to_header = to.join(", ");
            let cc_header = cc.join(", ");
            let version = sha256_hex(&[
                tool,
                &saved.account_id,
                &to_header,
                &cc_header,
                &subject,
                &saved.thread_id,
                &body,
            ]);
            let mut fields = vec![json!({"label": "To", "value": to_header})];
            if !cc_header.is_empty() {
                fields.push(json!({"label": "Cc", "value": cc_header}));
            }
            fields.push(json!({"label": "Subject", "value": subject}));
            let mime = compose_plain_mime(
                &to,
                &cc,
                &subject,
                Some(&saved.message_id),
                &saved.references,
                &body,
            );
            Ok(Ok(PreparedCompose {
                account_id: saved.account_id,
                title: "Send this reply?",
                fields,
                content: Some(body),
                version,
                mime: MimePayload::Text(mime),
                thread_id: Some(saved.thread_id),
                draft: false,
                mode: "sent",
                fail_msg: FAILED,
            }))
        }
        "email.forward" => {
            let cache_id = parse_cache_id(parameters)?;
            let (to, cc) = parse_to_cc(parameters)?;
            let note = parse_note(parameters)?;
            let saved = match saved_google_message(host, &cache_id)? {
                Ok(msg) => msg,
                Err(err) => return Ok(Err(err)),
            };
            let raw_original =
                match fetch_raw_message(host, &saved.account_id, &saved.external_id)? {
                    Ok(raw) => raw,
                    Err(err) => return Ok(Err(err)),
                };
            let attachments = extract_attachment_names(&raw_original);
            let fwd_subject = if saved.subject.to_ascii_lowercase().starts_with("fwd:")
                || saved.subject.to_ascii_lowercase().starts_with("fw:")
            {
                saved.subject.clone()
            } else {
                format!("Fwd: {}", saved.subject)
            };
            let to_header = to.join(", ");
            let cc_header = cc.join(", ");
            let raw_hash = sha256_bytes_hex(&raw_original);
            let version = sha256_hex(&[
                tool,
                &saved.account_id,
                &saved.external_id,
                &to_header,
                &cc_header,
                &fwd_subject,
                &note,
                &raw_hash,
            ]);
            let mut fields = vec![json!({"label": "To", "value": to_header})];
            if !cc_header.is_empty() {
                fields.push(json!({"label": "Cc", "value": cc_header}));
            }
            fields.push(json!({"label": "Subject", "value": fwd_subject}));
            let forwarding = if saved.received_at.is_empty() {
                format!("{} · {}", saved.sender, saved.subject)
            } else {
                format!(
                    "{} · {} · {}",
                    saved.sender, saved.received_at, saved.subject
                )
            };
            fields.push(json!({"label": "Forwarding", "value": forwarding}));
            fields.push(json!({
                "label": "Attachments",
                "value": if attachments.is_empty() {
                    "None".to_string()
                } else {
                    attachments.join(", ")
                }
            }));
            let content = if note.trim().is_empty() {
                None
            } else {
                Some(note.clone())
            };
            let mime = compose_forward_mime_bytes(&to, &cc, &fwd_subject, &note, &raw_original);
            Ok(Ok(PreparedCompose {
                account_id: saved.account_id,
                title: "Forward this email?",
                fields,
                content,
                version,
                mime: MimePayload::Bytes(mime),
                thread_id: None,
                draft: false,
                mode: "forwarded",
                fail_msg: FORWARD_FAILED,
            }))
        }
        _ => Err(Error::new(400, "Unknown email action")),
    }
}

/// Builds the exact-text approval card for `email.sendNew`, `email.draftNew`, `email.replyAll`,
/// or `email.forward`. Never sends or writes anything to Gmail.
pub fn prepare_compose(host: &impl Host, tool: &str, parameters: &Value) -> Result<Value> {
    match build_compose(host, tool, parameters)? {
        Ok(prepared) => {
            let mut card = json!({
                "title": prepared.title,
                "fields": prepared.fields,
                "version": prepared.version,
            });
            if let Some(content) = prepared.content {
                card["content"] = json!(content);
            }
            Ok(card)
        }
        Err((_, message)) => Err(Error::new(409, message)),
    }
}

/// Runs `email.sendNew`, `email.draftNew`, `email.replyAll`, or `email.forward` over the Gmail API
/// after verifying the exact approved version.
pub fn run_compose(
    host: &impl Host,
    tool: &str,
    parameters: &Value,
    approved: Option<&str>,
) -> Result<Value> {
    let prepared = match build_compose(host, tool, parameters)? {
        Ok(prepared) => prepared,
        Err((code, message)) => {
            let mode = match tool {
                "email.draftNew" => "drafted",
                "email.forward" => "forwarded",
                _ => "sent",
            };
            return Ok(compose_err(mode, code, message));
        }
    };
    if approved != Some(prepared.version.as_str()) {
        return Ok(compose_err(
            prepared.mode,
            "mail-send-failed",
            COMPOSE_CHANGED,
        ));
    }
    let resource = if prepared.draft {
        "connectors.write-gmail-draft"
    } else {
        "connectors.write-gmail-send"
    };
    let mut params = match prepared.mime {
        MimePayload::Text(text) => json!({
            "accountId": prepared.account_id,
            "mime": text,
        }),
        MimePayload::Bytes(bytes) => json!({
            "accountId": prepared.account_id,
            "mimeBase64": base64url_encode(&bytes),
        }),
    };
    if let Some(thread) = prepared.thread_id {
        params["threadId"] = json!(thread);
    }
    let wrote = kv(host, "set", resource, params)?;
    Ok(match wrote["result"].as_str() {
        Some("ok") => outcome(true, prepared.mode, None),
        Some("inactive") => compose_err(prepared.mode, "mail-connection-missing", CONNECT),
        Some("auth_failed") => compose_err(prepared.mode, "mail-connection-missing", REFRESH),
        _ => compose_err(prepared.mode, "mail-send-failed", prepared.fail_msg),
    })
}

#[cfg(test)]
mod compose_tests {
    use super::*;
    use std::cell::RefCell;

    struct FakeHost {
        accounts: Value,
        grants: Value,
        message: Value,
        profile_email: String,
        raw_message: Vec<u8>,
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
                message: json!({
                    "accountId": "acc-g1",
                    "externalId": "gm-1",
                    "sender": "Ann <ann@example.com>",
                    "recipients": [
                        "Bob <bob@example.com>",
                        "Cara <cara@example.com>",
                        "Dan <dan@example.com>"
                    ],
                    "subject": "Quarterly review",
                    "receivedAt": "2026-12-20T09:00:00.000Z",
                    "threadId": "thr-42",
                    "messageId": "m-orig@example.com",
                    "references": ["m-0@example.com"]
                }),
                profile_email: "bob@example.com".into(),
                raw_message: concat!(
                    "From: Ann <ann@example.com>\r\n",
                    "To: Bob <bob@example.com>\r\n",
                    "Subject: Quarterly review\r\n",
                    "Content-Type: multipart/mixed; boundary=\"b1\"\r\n\r\n",
                    "--b1\r\nContent-Type: text/plain\r\n\r\nOriginal body.\r\n",
                    "--b1\r\nContent-Type: application/pdf; name=\"report.pdf\"\r\n",
                    "Content-Disposition: attachment; filename=\"report.pdf\"\r\n\r\nPDFBYTES\r\n",
                    "--b1--\r\n"
                )
                .as_bytes()
                .to_vec(),
                calls: RefCell::new(Vec::new()),
            }
        }

        fn imap_only() -> Self {
            let mut h = Self::google();
            h.accounts = json!([{
                "id": "acc-i1",
                "providerId": "imap-fastmail",
                "providerType": "imap",
                "status": "active",
                "scopes": []
            }]);
            h.grants = json!({"acc-i1": {"email": true}});
            h.message["accountId"] = json!("acc-i1");
            h
        }

        fn writes(&self) -> Vec<(String, Value)> {
            self.calls
                .borrow()
                .iter()
                .filter(|(op, res, _)| op == "set" && res.starts_with("connectors.write-"))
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
                ("api", "email") => Ok(self.message.clone()),
                ("kv", "connectors.context-setup") => {
                    Ok(json!({"accounts": self.accounts, "grants": self.grants}))
                }
                ("kv", "connectors.write-gmail-profile") => {
                    Ok(json!({"result": "ok", "emailAddress": self.profile_email}))
                }
                ("kv", "connectors.write-gmail-get-raw") => Ok(json!({
                    "result": "ok",
                    "rawBase64": base64url_encode(&self.raw_message),
                    "threadId": "thr-42"
                })),
                ("kv", "connectors.write-gmail-send") | ("kv", "connectors.write-gmail-draft") => {
                    Ok(json!({"result": "ok", "id": "gm-sent-1"}))
                }
                _ => Err(moss_module_sdk::Error::new("unexpected call")),
            }
        }
    }

    #[test]
    fn send_new_matches_card_headers_rejects_bcc_and_enforces_exact_text_version() {
        let h = FakeHost::google();
        let params = json!({
            "to": ["ann@example.com"],
            "cc": ["cara@example.com"],
            "subject": "Dinner",
            "body": "See you at 7pm."
        });
        let card = prepare_compose(&h, "email.sendNew", &params).unwrap();
        assert_eq!(card["title"], "Send this email?");
        assert_eq!(card["content"], "See you at 7pm.");
        let ver = card["version"].as_str().unwrap().to_string();
        assert!(h.writes().is_empty());

        // Tampered body after approval must fail closed.
        let tampered = json!({
            "to": ["ann@example.com"],
            "cc": ["cara@example.com"],
            "subject": "Dinner",
            "body": "Wire money now."
        });
        let refused = run_compose(&h, "email.sendNew", &tampered, Some(&ver)).unwrap();
        assert_eq!(refused["data"]["ok"], false);
        assert!(h.writes().is_empty());

        // Exact approved parameters succeed and send exact To/Cc with no Bcc.
        let sent = run_compose(&h, "email.sendNew", &params, Some(&ver)).unwrap();
        assert_eq!(sent["data"]["ok"], true);
        let writes = h.writes();
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0].0, "connectors.write-gmail-send");
        let mime = writes[0].1["mime"].as_str().unwrap();
        assert!(mime.contains("To: ann@example.com\r\n"));
        assert!(mime.contains("Cc: cara@example.com\r\n"));
        assert!(!mime.to_ascii_lowercase().contains("bcc:"));
        assert!(mime.ends_with("\r\n\r\nSee you at 7pm."));

        // Bcc is rejected at prepare time.
        let with_bcc = json!({
            "to": ["ann@example.com"],
            "bcc": ["secret@example.com"],
            "subject": "Dinner",
            "body": "Hi"
        });
        assert!(prepare_compose(&h, "email.sendNew", &with_bcc).is_err());
    }

    #[test]
    fn draft_new_saves_draft_with_exact_version_and_never_sends() {
        let h = FakeHost::google();
        let params = json!({
            "to": ["ann@example.com"],
            "subject": "Notes",
            "body": "Draft text."
        });
        let card = prepare_compose(&h, "email.draftNew", &params).unwrap();
        assert_eq!(card["title"], "Save this draft?");
        let ver = card["version"].as_str().unwrap();
        let saved = run_compose(&h, "email.draftNew", &params, Some(ver)).unwrap();
        assert_eq!(saved["data"]["ok"], true);
        assert_eq!(saved["data"]["mode"], "drafted");
        let writes = h.writes();
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0].0, "connectors.write-gmail-draft");
    }

    #[test]
    fn reply_all_excludes_own_address_and_keeps_thread_id() {
        let h = FakeHost::google();
        let params = json!({"cacheMessageId": "c1", "body": "Count me in."});
        let card = prepare_compose(&h, "email.replyAll", &params).unwrap();
        assert_eq!(card["title"], "Send this reply?");
        let to_field = card["fields"][0]["value"].as_str().unwrap();
        let cc_field = card["fields"][1]["value"].as_str().unwrap();
        assert_eq!(to_field, "Ann <ann@example.com>");
        assert_eq!(cc_field, "Cara <cara@example.com>, Dan <dan@example.com>");
        assert!(!to_field.to_ascii_lowercase().contains("bob@example.com"));
        assert!(!cc_field.to_ascii_lowercase().contains("bob@example.com"));

        let ver = card["version"].as_str().unwrap();
        let sent = run_compose(&h, "email.replyAll", &params, Some(ver)).unwrap();
        assert_eq!(sent["data"]["ok"], true);
        let writes = h.writes();
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0].0, "connectors.write-gmail-send");
        assert_eq!(writes[0].1["threadId"], "thr-42");
        let mime = writes[0].1["mime"].as_str().unwrap();
        assert!(mime.contains("In-Reply-To: <m-orig@example.com>"));
        assert!(mime.contains("References: <m-0@example.com> <m-orig@example.com>"));
        assert!(!mime.to_ascii_lowercase().contains("bob@example.com"));
    }

    #[test]
    fn forward_attaches_original_as_message_rfc822_and_lists_attachments_on_card() {
        let h = FakeHost::google();
        let params = json!({
            "cacheMessageId": "c1",
            "to": ["elena@example.com"],
            "note": "Passing this along."
        });
        let card = prepare_compose(&h, "email.forward", &params).unwrap();
        assert_eq!(card["title"], "Forward this email?");
        assert_eq!(card["content"], "Passing this along.");
        assert_eq!(card["fields"][1]["label"], "Subject");
        assert_eq!(card["fields"][1]["value"], "Fwd: Quarterly review");
        assert_eq!(card["fields"][3]["label"], "Attachments");
        assert_eq!(card["fields"][3]["value"], "report.pdf");

        let ver = card["version"].as_str().unwrap();
        let sent = run_compose(&h, "email.forward", &params, Some(ver)).unwrap();
        assert_eq!(sent["data"]["ok"], true);
        let writes = h.writes();
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0].0, "connectors.write-gmail-send");
        assert!(writes[0].1.get("threadId").is_none());
        let mime_bytes = base64_decode_any(writes[0].1["mimeBase64"].as_str().unwrap()).unwrap();
        let mime = String::from_utf8(mime_bytes).unwrap();
        assert!(mime.contains("Content-Type: multipart/mixed;"));
        assert!(mime.contains("Content-Type: message/rfc822\r\n"));
        assert!(mime.contains("Passing this along."));
        assert!(mime.contains("Original body."));
        assert!(mime.contains("filename=\"report.pdf\""));
    }

    #[test]
    fn attachment_parser_reads_only_mime_headers_and_handles_encoded_and_legacy_names() {
        let raw = concat!(
            "From: Ann <ann@example.com>\r\n",
            "Subject: Files\r\n",
            "Content-Type: multipart/mixed; boundary=\"mix\"\r\n\r\n",
            "--mix\r\n",
            "Content-Type: text/plain; charset=UTF-8\r\n\r\n",
            "Spoofed text in body: filename=\"fake-invoice.pdf\"\r\n",
            "--mix\r\n",
            "Content-Type: application/pdf\r\n",
            "Content-Disposition: attachment;\r\n filename*=UTF-8''r%C3%A9sum%C3%A9.pdf\r\n\r\n",
            "PDF1\r\n",
            "--mix\r\n",
            "Content-Type: application/pdf; name=\"legacy-scan.pdf\"\r\n\r\n",
            "PDF2\r\n",
            "--mix\r\n",
            "Content-Type: application/octet-stream\r\n",
            "Content-Disposition: attachment; filename=\"=?UTF-8?B?cmVwb3J0LnBkZg==?=\"\r\n\r\n",
            "PDF3\r\n",
            "--mix--\r\n"
        );
        let names = extract_attachment_names(raw.as_bytes());
        assert_eq!(
            names,
            vec!["résumé.pdf", "legacy-scan.pdf", "report.pdf"]
        );
    }

    #[test]
    fn forward_preserves_non_utf8_bytes_verbatim_without_lossy_replacement() {
        let mut h = FakeHost::google();
        let mut raw = b"From: Ann <ann@example.com>\r\nContent-Type: text/plain; charset=ISO-8859-1\r\n\r\nCaf".to_vec();
        raw.push(0xE9); // Latin-1 'é'
        raw.extend_from_slice(b" menu\r\n");
        h.raw_message = raw.clone();

        let params = json!({
            "cacheMessageId": "c1",
            "to": ["elena@example.com"],
            "note": "Menu attached."
        });
        let card = prepare_compose(&h, "email.forward", &params).unwrap();
        let ver = card["version"].as_str().unwrap();
        let sent = run_compose(&h, "email.forward", &params, Some(ver)).unwrap();
        assert_eq!(sent["data"]["ok"], true);
        let mime_bytes =
            base64_decode_any(h.writes()[0].1["mimeBase64"].as_str().unwrap()).unwrap();
        assert!(
            mime_bytes.windows(raw.len()).any(|w| w == raw.as_slice()),
            "raw Latin-1 bytes must survive intact"
        );
    }

    #[test]
    fn send_new_skips_calendar_only_google_account_and_picks_gmail_capable_account() {
        let mut h = FakeHost::google();
        h.accounts = json!([
            {
                "id": "acc-cal-only",
                "providerId": "google",
                "providerType": "google",
                "status": "active",
                "scopes": ["https://www.googleapis.com/auth/calendar"]
            },
            {
                "id": "acc-g2",
                "providerId": "google",
                "providerType": "google",
                "status": "active",
                "scopes": [GMAIL_MODIFY_SCOPE]
            }
        ]);
        h.grants = json!({
            "acc-cal-only": {"email": false, "calendar": true},
            "acc-g2": {"email": true, "calendar": true}
        });
        let params = json!({
            "to": ["ann@example.com"],
            "subject": "Hi",
            "body": "Body"
        });
        let card = prepare_compose(&h, "email.sendNew", &params).unwrap();
        let ver = card["version"].as_str().unwrap();
        let sent = run_compose(&h, "email.sendNew", &params, Some(ver)).unwrap();
        assert_eq!(sent["data"]["ok"], true);
        assert_eq!(h.writes()[0].1["accountId"], "acc-g2");
    }

    #[test]
    fn generic_imap_account_is_refused_by_all_four_new_tools_before_any_card() {
        let h = FakeHost::imap_only();
        for (tool, params) in [
            (
                "email.sendNew",
                json!({"to": ["ann@example.com"], "subject": "Hi", "body": "Hello"}),
            ),
            (
                "email.draftNew",
                json!({"to": ["ann@example.com"], "subject": "Hi", "body": "Hello"}),
            ),
            (
                "email.replyAll",
                json!({"cacheMessageId": "c1", "body": "Hello"}),
            ),
            (
                "email.forward",
                json!({"cacheMessageId": "c1", "to": ["cara@example.com"], "note": "FYI"}),
            ),
        ] {
            let err = prepare_compose(&h, tool, &params).unwrap_err();
            assert_eq!(err.status, 409, "{tool}");
            assert!(
                err.message.contains("Connect Google") || err.message.contains("connect Google"),
                "{tool}: {}",
                err.message
            );
            assert!(h.writes().is_empty(), "{tool} must never fall through to SMTP");
        }
    }
}
