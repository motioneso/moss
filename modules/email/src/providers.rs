//! The thread provider and the monitor provider. Other modules call these through Email's
//! public API. Both read only the signed-in person's cached mail and hand back trimmed shapes.
use crate::{kv, Error, Result};
use moss_module_sdk::Host;
use regex::Regex;
use serde_json::{json, Value};
use std::sync::OnceLock;

/// Longest body excerpt handed to a thread judgement, per message.
pub const THREAD_EXCERPT_CAP: usize = 4_000;
const RECENT_HOURS: i64 = 48;
const EXPIRY_DAYS: i64 = 7;
const TITLE_CHARS: usize = 200;
const DEFAULT_SIGNALS: usize = 20;
const MAX_SIGNALS: usize = 100;

/// The bare, lower-cased address of a sender header such as `Sarah Kim <Sarah@Kim.Example>`.
pub fn sender_address(from: &str) -> String {
    let inner = from.find('<').and_then(|open| {
        from[open + 1..]
            .find('>')
            .map(|close| &from[open + 1..open + 1 + close])
    });
    inner.unwrap_or(from).trim().to_lowercase()
}

fn user_addresses(input: &Value) -> Vec<String> {
    input["userAddresses"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a.as_str().map(|a| a.trim().to_lowercase()))
        .collect()
}

fn shape(row: &Value, mine: &[String]) -> Value {
    let address = sender_address(row["sender"].as_str().unwrap_or(""));
    json!({
        "externalId": row["externalId"], "cacheMessageId": row["cacheMessageId"],
        "fromIsUser": mine.contains(&address), "fromAddress": address,
        "subject": row["subject"].as_str().unwrap_or(""), "receivedAt": row["receivedAt"],
        "bodyExcerpt": row["bodyExcerpt"].as_str().unwrap_or("").chars().take(THREAD_EXCERPT_CAP).collect::<String>(),
    })
}

pub fn thread_messages(host: &impl Host, input: &Value) -> Result<Value> {
    let Some(reference) = input["threadRef"].as_str().filter(|r| !r.is_empty()) else {
        return Err(Error::new(400, "threadRef is required"));
    };
    let mine = user_addresses(input);
    let rows = kv(
        host,
        "get",
        "email.thread",
        json!({"mode":"thread","threadRef":reference}),
    )?;
    let messages: Vec<Value> = rows
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| shape(r, &mine))
        .collect();
    Ok(json!({"messages":messages}))
}

pub fn newer_threads(host: &impl Host, input: &Value) -> Result<Value> {
    let mine = user_addresses(input);
    let rows = kv(
        host,
        "get",
        "email.thread",
        json!({"mode":"newer","threads":input["threads"]}),
    )?;
    let threads: Vec<Value> = rows
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| json!({"threadRef":r["threadRef"],"newest":shape(&r["newest"], &mine)}))
        .collect();
    Ok(json!({"threads":threads}))
}

const REPLY: [&str; 7] = [
    "reply",
    "respond",
    "let me know",
    "can you",
    "please review",
    "follow up",
    "question",
];

fn has_by_date(text: &str) -> bool {
    // Matches the old pattern "by [a-z]+ [0-9]" anywhere in the text, for example "by friday 5".
    let bytes = text.as_bytes();
    let mut from = 0;
    while let Some(i) = text[from..].find("by ") {
        let mut j = from + i + 3;
        let letters = bytes[j..]
            .iter()
            .take_while(|b| b.is_ascii_lowercase())
            .count();
        j += letters;
        if letters > 0
            && bytes.get(j) == Some(&b' ')
            && bytes.get(j + 1).is_some_and(u8::is_ascii_digit)
        {
            return true;
        }
        from += i + 1;
    }
    false
}

fn needs_reply(lower: &str) -> bool {
    REPLY.iter().any(|p| lower.contains(p)) || lower.contains("action needed")
}

fn is_urgent(lower: &str) -> bool {
    // "time.sensitive": the word time, any one character, then sensitive.
    let timed = lower.match_indices("time").any(|(i, _)| {
        let mut rest = lower[i + 4..].chars();
        rest.next().is_some() && rest.as_str().starts_with("sensitive")
    });
    lower.contains("urgent")
        || lower.contains("asap")
        || lower.contains("deadline")
        || timed
        || has_by_date(lower)
}

/// JavaScript treats U+FEFF as white space and ends a line at CR, LF, U+2028 and U+2029. The
/// patterns spell that out because the regex crate does neither.
const WS: &str = r"[\s\x{FEFF}]";
const NOT_WS: &str = r"[^\s\x{FEFF}]";
const NOT_EOL: &str = r"[^\n\r\x{2028}\x{2029}]";

fn patterns() -> &'static [Regex; 3] {
    static PATTERNS: OnceLock<[Regex; 3]> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        let (ws, non_ws, non_eol) = (WS, NOT_WS, NOT_EOL);
        [
            Regex::new(&format!(
                r"(?i)https?://{non_ws}*[?&](token|access_token|session|auth|api_key|apikey|secret|client_secret|code|refresh_token){non_ws}*"
            )),
            Regex::new(&format!(r"(?i)(?-u:\b)bearer{ws}+{non_ws}{{6,}}")),
            // Group 1 keeps the line break the line starts after, so only the line is replaced.
            Regex::new(&format!(
                r"(?im)(^|[\r\x{{2028}}\x{{2029}}]){non_eol}*(password|passwd|api[_\s\x{{FEFF}}-]?key|secret[_\s\x{{FEFF}}-]?key|auth[_\s\x{{FEFF}}-]?token|session[_\s\x{{FEFF}}-]?token|bearer{ws}+{non_ws}{{6,}}|private[_\s\x{{FEFF}}-]?key|access[_\s\x{{FEFF}}-]?token){ws}*[:=]{ws}*{non_ws}+{non_eol}*"
            )),
        ]
        .map(|p| p.expect("the redaction patterns are valid"))
    })
}

/// Removes links that carry credentials, bearer values and lines that assign a secret.
pub fn sanitize(text: &str) -> String {
    let [link, bearer, line] = patterns();
    let text = link.replace_all(text, "[link removed]");
    let text = bearer.replace_all(&text, "[redacted]");
    line.replace_all(&text, "${1}[redacted]").into_owned()
}

/// The first `units` UTF-16 units, as `String.prototype.slice(0, units)` takes them. A pair cut
/// in half becomes U+FFFD, since a Rust string cannot hold half a pair.
fn cut(text: &str, units: usize) -> String {
    let kept: Vec<u16> = text.encode_utf16().take(units).collect();
    String::from_utf16_lossy(&kept)
}

fn plus_days(time: &str, days: i64) -> Option<String> {
    let at = chrono::DateTime::parse_from_rfc3339(time).ok()?;
    Some((at + chrono::Duration::days(days)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}

/// Cached messages of the named accounts from the last 48 hours that read as needing a reply or
/// as time sensitive. The caller names the accounts whose email feature is switched on.
pub fn monitor_signals(host: &impl Host, input: &Value) -> Result<Value> {
    let accounts = input["accountIds"].clone();
    if accounts.as_array().map_or(true, Vec::is_empty) {
        return Ok(json!({"signals":[]}));
    }
    let clock = host.call("context", "read", "call", json!({}))?;
    let now = chrono::DateTime::parse_from_rfc3339(clock["now"].as_str().unwrap_or(""))
        .map_err(|_| Error::new(503, "Email clock is unavailable"))?;
    let since = (now - chrono::Duration::hours(RECENT_HOURS))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let max = input["maxSignals"]
        .as_u64()
        .map_or(DEFAULT_SIGNALS, |m| (m as usize).min(MAX_SIGNALS));
    let rows = kv(
        host,
        "get",
        "email.recent",
        json!({"mode":"recent","accountIds":accounts,"since":since}),
    )?;
    let mut signals = Vec::new();
    for row in rows.as_array().into_iter().flatten() {
        if signals.len() >= max {
            break;
        }
        let (subject, snippet) = (
            row["subject"].as_str().unwrap_or(""),
            row["snippet"].as_str(),
        );
        let text = [
            subject,
            snippet.unwrap_or(""),
            row["summary"].as_str().unwrap_or(""),
        ]
        .join(" ")
        .to_lowercase();
        let (reply, urgent) = (needs_reply(&text), is_urgent(&text));
        if !reply && !urgent {
            continue;
        }
        let hash = row["hash"].as_str().unwrap_or("");
        let received = row["receivedAt"].as_str().unwrap_or("");
        let summary = match snippet {
            Some(s) if !s.is_empty() => cut(&sanitize(s), TITLE_CHARS),
            _ if urgent => "Time-sensitive message needs attention".to_string(),
            _ => "Message likely needs a reply".to_string(),
        };
        signals.push(json!({
            "source": "email", "stableKey": format!("email:{hash}"), "sourceRefHash": hash,
            "signalType": if urgent { "time_sensitive_follow_up" } else { "needs_reply_soon" },
            "title": cut(&sanitize(subject), TITLE_CHARS), "summary": summary,
            "occurredAt": received, "expiresAt": plus_days(received, EXPIRY_DAYS),
            "priorityCandidate": {},
        }));
    }
    Ok(
        json!({"signals":signals,"checkedAt":now.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)}),
    )
}
