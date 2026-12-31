//! Pure parsing of one chat frame.

use super::snapshot::time_ms;
use crate::*;
use serde_json::Value;

fn kind_of(m: &Value) -> MessageKind {
    let has = |k: &str| m.get(k).map(|v| !v.is_null()).unwrap_or(false);
    if has("file") {
        MessageKind::File
    } else if has("question") || has("asked") {
        MessageKind::Question
    } else if has("card") || has("news") {
        MessageKind::Card
    } else if m
        .get("text")
        .and_then(Value::as_str)
        .map(|t| !t.is_empty())
        .unwrap_or(false)
    {
        MessageKind::Text
    } else {
        MessageKind::Other
    }
}

pub fn parse_chat(v: &Value) -> Result<Chat, BackendError> {
    let key = v
        .get("key")
        .and_then(Value::as_str)
        .ok_or_else(|| BackendError::Refused("chat has no key".into()))?;
    // A coordinator chat is keyed "p:<space>".
    let coordinator_chat = key.starts_with("p:");
    let working = v.get("working").and_then(Value::as_bool).unwrap_or(false);
    let raw = v
        .get("messages")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let n = raw.len();
    let mut messages = Vec::with_capacity(n);
    for (i, m) in raw.iter().enumerate() {
        let id = m
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| BackendError::Refused("message has no id".into()))?;
        let kind = kind_of(m);
        let sender = match m.get("who").and_then(Value::as_str) {
            _ if m.get("brief").map(|b| !b.is_null()).unwrap_or(false) => Sender::Unmarked,
            Some("you") => Sender::Person,
            Some("agent") if kind == MessageKind::Card => Sender::Unmarked,
            Some("agent") if coordinator_chat => Sender::Coordinator,
            Some("agent") => Sender::Agent,
            _ => Sender::Unmarked,
        };
        messages.push(Message {
            id: id.to_string(),
            sender,
            kind,
            text: m
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            at: m.get("at").and_then(time_ms),
            settled: !(working && i + 1 == n) && m.get("waiting") != Some(&Value::Bool(true)),
        });
    }
    Ok(Chat {
        key: ChatKey(key.to_string()),
        program: v.get("cli").and_then(Value::as_str).map(String::from),
        messages,
        working,
        finished: v.get("finished").and_then(Value::as_bool).unwrap_or(false),
    })
}
