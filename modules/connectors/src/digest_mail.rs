//! The host-only digest call, absent from `provides`. Sends the notification digest to the signed-in person's own address
//! through their first active Google account, else their first active IMAP account. It
//! applies none of the reply path's gates because the digest is a scheduled send the person
//! switched on in Settings. The recipient comes from the caller (the host reads it from the
//! signed-in person's own user row).
use crate::email_writes::subject_header;
use crate::{kv, Error, Result};
use moss_module_sdk::Host;
use serde_json::{json, Value};

/// Host-only handler address, not a job queue any module can enqueue.
pub const QUEUE: &str = "connectors.digest-mail";

/// Host-only question: can this person's digest be sent from any account?
pub const SENDER_QUEUE: &str = "connectors.digest-sender";

const BODY_MAX: usize = 200_000;

fn google_can_send(account: &Value, grants: &Value) -> bool {
    let id = account["id"].as_str().unwrap_or("");
    if grants[id]["email"] == false {
        return false;
    }
    let scopes: Vec<String> = account["scopes"]
        .as_array()
        .map(|s| {
            s.iter()
                .filter_map(|s| s.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    scopes.is_empty() || crate::grants::effective(&scopes, &Value::Null)["email"] == true
}

/// The first active mail-capable Google account, else the first active IMAP account. Returns the
/// account id and whether it is Google. Calendar-only Google accounts fall through to IMAP.
fn sender(accounts: &Value, grants: &Value) -> Option<(String, bool)> {
    let active = |kind: &str| {
        accounts.as_array().into_iter().flatten().find(|a| {
            a["status"] == "active"
                && a["providerType"] == kind
                && (kind != "google" || google_can_send(a, grants))
        })
    };
    let google = active("google").map(|a| (a["id"].as_str().unwrap_or("").to_string(), true));
    google.or_else(|| active("imap").map(|a| (a["id"].as_str().unwrap_or("").to_string(), false)))
}

pub fn has_sender(host: &impl Host) -> Result<Value> {
    let setup = kv(host, "get", "connectors.context-setup", json!({}))?;
    Ok(json!({"available": sender(&setup["accounts"], &setup["grants"]).is_some()}))
}

fn clean(value: &str) -> String {
    value.replace(['\r', '\n'], " ").trim().to_string()
}

fn mime(to: &str, subject: &str, body: &str) -> String {
    let head = [
        format!("To: {to}"),
        format!("Subject: {}", subject_header(subject)),
        "MIME-Version: 1.0".to_string(),
        "Content-Type: text/plain; charset=UTF-8".to_string(),
        "Content-Transfer-Encoding: 8bit".to_string(),
    ];
    let body = body
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n");
    format!("{}\r\n\r\n{}", head.join("\r\n"), body)
}

pub fn send(host: &impl Host, input: &Value) -> Result<Value> {
    let to = clean(input["to"].as_str().unwrap_or(""));
    let subject = clean(input["subject"].as_str().unwrap_or(""));
    let body = input["body"].as_str().unwrap_or("");
    if to.is_empty() || subject.is_empty() || body.trim().is_empty() || body.len() > BODY_MAX {
        return Err(Error::new(400, "to, subject and body are required"));
    }
    let setup = kv(host, "get", "connectors.context-setup", json!({}))?;
    let Some((account, google)) = sender(&setup["accounts"], &setup["grants"]) else {
        return Ok(json!({"sent":false,"reason":"no-sender"}));
    };
    let text = mime(&to, &subject, body);
    let (resource, params) = if google {
        (
            "connectors.write-gmail-send",
            json!({"accountId":account,"mime":text}),
        )
    } else {
        (
            "connectors.write-imap-send",
            json!({"accountId":account,"mime":text,"to":to}),
        )
    };
    let wrote = kv(host, "set", resource, params)?;
    Ok(match wrote["result"].as_str() {
        Some("ok") => json!({"sent":true}),
        _ => json!({"sent":false,"reason":"failed"}),
    })
}
