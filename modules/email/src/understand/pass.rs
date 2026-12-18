//! One understanding pass. It reads pending cached messages from the host, asks the
//! person's configured model (through the router, never by name) and stores the result.
//! Only the cached subject, sender and preview text go into a prompt, and nothing from a
//! message is logged or returned to the caller.
use super::extract::{self, Extract, Parsed};
use super::otp::{sign_in_code_decision, SignInCode};
use super::sorting::{self, Decision, UserSentLast};
use super::text::sender_address;
use crate::{kv, Error, Result};
use moss_module_sdk::Host;
use serde_json::{json, Value};

/// The sorting questions come back as six numbers, so a short answer is enough.
const SORTING_TOKENS: u64 = 200;
const EXTRACT_TOKENS: u64 = 1500;
pub const QUEUE: &str = "email-understand";
const JOB_BATCH_LIMIT: i64 = 10;
const JOB_RECENT_HOURS: i64 = 24;
const JOB_DAILY_CAP: i64 = 200;

/// Produces a deterministic RFC 4122-shaped UUID string from an arbitrary seed so
/// idempotent job coalescing works in WASM without extra dependencies.
fn stable_uuid(seed: &str) -> String {
    let mut h1: u64 = 0xcbf29ce484222325;
    let mut h2: u64 = 0x84222325cbf29ce4;
    for (i, &b) in seed.as_bytes().iter().enumerate() {
        h1 ^= u64::from(b);
        h1 = h1.wrapping_mul(0x100000001b3);
        h2 ^= u64::from(b).wrapping_add(i as u64);
        h2 = h2.wrapping_mul(0x100000001b3);
    }
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&h1.to_be_bytes());
    bytes[8..].copy_from_slice(&h2.to_be_bytes());
    bytes[6] = (bytes[6] & 0x0f) | 0x50; // version 5
    bytes[8] = (bytes[8] & 0x3f) | 0x80; // RFC 4122 variant
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3],
        bytes[4], bytes[5],
        bytes[6], bytes[7],
        bytes[8], bytes[9],
        bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
    )
}

/// Enqueues an on-arrival understanding pass whenever a mail sync saves new messages.
/// Uses a fresh idempotency key so a second arrival in the same minute (e.g. via IMAP IDLE)
/// is never dropped against an already-completed pass; concurrent passes are serialized on
/// the host by the per-owner alert lock and `pending()` skips already-analysed mail.
pub fn enqueue_sync(host: &impl Host) -> Result<Value> {
    let context = host.call("context", "read", "call", json!({}))?;
    let now = context["now"]
        .as_str()
        .ok_or_else(|| Error::new(500, "Missing call clock"))?;
    let key = host.call("context", "uuid", "new", json!({}))?;
    let idempotency_key = key["id"]
        .as_str()
        .ok_or_else(|| Error::new(500, "Missing job key"))?;
    let queued = host.call(
        "jobs",
        "enqueue-options",
        QUEUE,
        json!({
            "params": {"trigger": "sync"},
            "idempotencyKey": idempotency_key,
            "availableAt": now,
        }),
    )?;
    Ok(json!({"enqueued": true, "jobId": queued["id"]}))
}

/// Runs one background `email-understand` job pass:
/// 1. Analyses up to 10 pending messages from the last 24h, subject to the 200/day cap.
/// 2. Checks for un-alerted important messages and raises them in Main chat (or defers until
///    quiet hours end, scheduling a `quiet-release` pass).
/// 3. Self-enqueues a `continue` pass if more recent pending messages remain under the daily cap.
pub fn run_job(host: &impl Host) -> Result<Value> {
    let batch = kv(
        host,
        "get",
        "email.understand",
        json!({
            "limit": JOB_BATCH_LIMIT,
            "recentHours": JOB_RECENT_HOURS,
            "dailyCap": JOB_DAILY_CAP,
        }),
    )?;
    let today = batch["today"].as_str().unwrap_or("").to_string();
    let own: Vec<String> = batch["ownAddresses"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let analysed_today = batch["analysedToday"].as_i64().unwrap_or(0);
    let has_more = batch["hasMore"].as_bool().unwrap_or(false);

    let (mut stored, mut failed, mut needs_configuration) = (0_i64, 0_i64, false);
    for message in batch["messages"].as_array().into_iter().flatten() {
        match one(host, message, &today, &own)? {
            Outcome::Stored => stored += 1,
            Outcome::Failed => failed += 1,
            Outcome::NeedsConfiguration => {
                needs_configuration = true;
                break;
            }
        }
    }

    let alert = kv(host, "set", "email.chat-alert", json!({}))?;
    if alert["outcome"].as_str() == Some("deferred") {
        if let Some(release_at) = alert["releaseAt"].as_str() {
            let key = stable_uuid(&format!("email-understand:quiet-release:{release_at}"));
            let _ = host.call(
                "jobs",
                "enqueue-options",
                QUEUE,
                json!({
                    "params": {"trigger": "quiet-release"},
                    "idempotencyKey": key,
                    "availableAt": release_at,
                }),
            );
        }
    }

    if has_more && stored > 0 && !needs_configuration && analysed_today + stored < JOB_DAILY_CAP {
        if let (Ok(context), Ok(key)) = (
            host.call("context", "read", "call", json!({})),
            host.call("context", "uuid", "new", json!({})),
        ) {
            if let (Some(now), Some(id)) = (context["now"].as_str(), key["id"].as_str()) {
                let _ = host.call(
                    "jobs",
                    "enqueue-options",
                    QUEUE,
                    json!({
                        "params": {"trigger": "continue"},
                        "idempotencyKey": id,
                        "availableAt": now,
                    }),
                );
            }
        }
    }

    Ok(json!({
        "analysed": stored,
        "failed": failed,
        "needsConfiguration": needs_configuration,
        "alert": alert,
    }))
}

enum Outcome {
    Stored,
    Failed,
    NeedsConfiguration,
}

fn ask(
    host: &impl Host,
    resource: &str,
    prompt: &str,
    tokens: u64,
) -> std::result::Result<String, String> {
    let reply = host
        .call(
            "ai",
            "generate",
            resource,
            json!({"prompt":prompt,"maxOutputTokens":tokens}),
        )
        .map_err(|e| e.message)?;
    reply["text"]
        .as_str()
        .map(String::from)
        .ok_or_else(|| "no reply".to_string())
}

fn parsed(message: &Value, today: &str) -> Parsed {
    let text = |k: &str| message[k].as_str().map(String::from);
    let snippet = text("snippet");
    Parsed {
        subject: text("subject").unwrap_or_default(),
        from: text("sender").unwrap_or_default(),
        body: text("bodyExcerpt")
            .or_else(|| snippet.clone())
            .unwrap_or_default(),
        snippet,
        received_day: text("receivedDay"),
        today: today.to_string(),
        has_list_unsubscribe: message["hasListUnsubscribe"].as_bool(),
    }
}

/// Settles a message with the sorting questions, or None when the general model must decide.
fn sorted(
    host: &impl Host,
    p: &Parsed,
    sign_in: SignInCode,
    sent_last: UserSentLast,
    known: bool,
) -> std::result::Result<Option<Extract>, String> {
    let reply = match ask(
        host,
        "structured",
        &sorting::build_prompt(p),
        SORTING_TOKENS,
    ) {
        Ok(reply) => reply,
        Err(error) if extract::needs_configuration(&error) => return Err(error),
        Err(_) => return Ok(None),
    };
    let Some(answers) = sorting::parse_answers(&reply) else {
        return Ok(None);
    };
    Ok(match sorting::decide(sign_in, sent_last, &answers) {
        Decision::Category(category) => Some(sorting::result_for(
            p,
            category,
            sorting::certainty(&answers),
            known,
        )),
        Decision::Unsure => None,
    })
}

fn analyse(
    host: &impl Host,
    message: &Value,
    today: &str,
    own: &[String],
) -> std::result::Result<Extract, String> {
    let p = parsed(message, today);
    if own.contains(&sender_address(&p.from)) {
        return Ok(extract::own_sent());
    }
    let sign_in = sign_in_code_decision(&p.subject, &p.body);
    if sign_in == SignInCode::HandsOver {
        return Ok(extract::otp_skipped());
    }
    let known = message["knownSender"].as_bool().unwrap_or(false);
    let sent_last = match message["threadLastSender"].as_str() {
        Some(s) if own.contains(&sender_address(s)) => UserSentLast::Yes,
        Some(_) => UserSentLast::No,
        None => UserSentLast::Unknown,
    };
    if let Some(done) = sorted(host, &p, sign_in, sent_last, known)? {
        return Ok(done);
    }
    let reply = ask(
        host,
        "chat",
        &extract::build_prompt(&p, known),
        EXTRACT_TOKENS,
    )?;
    if extract::model_says_sign_in_code(&reply, sign_in) {
        return Ok(extract::otp_skipped());
    }
    let parsed_reply = extract::safe_parse(&reply, &p);
    if parsed_reply
        .signals
        .get("confidence")
        .and_then(Value::as_f64)
        .unwrap_or(0.0)
        <= 0.0
        && parsed_reply.category().is_none()
    {
        return Err("structured output".into());
    }
    Ok(extract::sanitize(&p, parsed_reply, known))
}

fn one(host: &impl Host, message: &Value, today: &str, own: &[String]) -> Result<Outcome> {
    let id = message["id"].clone();
    match analyse(host, message, today, own) {
        Ok(result) => {
            kv(
                host,
                "set",
                "email.understand",
                json!({
                "action":"result","id":id,"summary":result.summary,"signals":result.signals}),
            )?;
            Ok(Outcome::Stored)
        }
        Err(error) if extract::needs_configuration(&error) => Ok(Outcome::NeedsConfiguration),
        Err(_) => {
            kv(
                host,
                "set",
                "email.understand",
                json!({"action":"fail","id":id}),
            )?;
            Ok(Outcome::Failed)
        }
    }
}

/// Runs one pass over at most `limit` pending messages and returns only counts.
pub fn run(host: &impl Host, limit: i64) -> Result<Value> {
    let batch = kv(host, "get", "email.understand", json!({"limit":limit}))?;
    let today = batch["today"].as_str().unwrap_or("").to_string();
    let own: Vec<String> = batch["ownAddresses"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let (mut stored, mut failed, mut needs_configuration) = (0, 0, false);
    for message in batch["messages"].as_array().into_iter().flatten() {
        match one(host, message, &today, &own)? {
            Outcome::Stored => stored += 1,
            Outcome::Failed => failed += 1,
            Outcome::NeedsConfiguration => {
                needs_configuration = true;
                break;
            }
        }
    }
    if needs_configuration && stored == 0 && failed == 0 {
        return Err(Error::new(
            409,
            "Email could not reach your AI service. Choose one in settings or try again later",
        ));
    }
    Ok(json!({"analysed":stored,"failed":failed,"needsConfiguration":needs_configuration}))
}

/// Reads one message's meaning without storing it. The caller supplies the message fields,
/// today's date and the person's own addresses. Used for live mail that is not cached.
pub fn triage(host: &impl Host, input: &Value) -> Result<Value> {
    let own: Vec<String> = input["ownAddresses"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let today = input["today"].as_str().unwrap_or("");
    Ok(match analyse(host, &input["message"], today, &own) {
        Ok(result) => json!({"summary":result.summary,"signals":result.signals}),
        Err(error) if extract::needs_configuration(&error) => {
            json!({"error":"needs_configuration"})
        }
        Err(_) => json!({"error":"failed"}),
    })
}

/// Today's date and the person's own addresses, for callers that triage live mail.
pub fn context(host: &impl Host) -> Result<Value> {
    let batch = kv(host, "get", "email.understand", json!({"contextOnly":true}))?;
    Ok(json!({"today":batch["today"],"ownAddresses":batch["ownAddresses"]}))
}
