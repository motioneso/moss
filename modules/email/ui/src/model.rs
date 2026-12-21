//! Settings rules shared by the screen and its tests.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Task creation choices as (value, label, description).
pub const MODES: [(&str, &str, &str); 4] = [
    ("off", "Off", "Never create tasks from email."),
    (
        "suggest",
        "Suggest",
        "Stage suggestions for your review (default).",
    ),
    (
        "auto_safe",
        "Auto for safe items",
        "Auto-add bills and hard deadlines; stage the rest.",
    ),
    (
        "auto",
        "Auto",
        "Auto-add anything your assistant is confident about.",
    ),
];

/// Display order for Email's "Ask me first" switches (spec §4).
/// Any additional switch declared by the manifest follows in API order.
pub const ASK_FIRST_ORDER: [&str; 8] = [
    "save_draft",
    "send_reply",
    "send_email",
    "forward",
    "archive",
    "label",
    "mark_read",
    "delete",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskFirstSwitch {
    pub key: String,
    pub label: String,
    #[serde(default = "default_ask")]
    pub ask: bool,
}

fn default_ask() -> bool {
    true
}

/// Parses and orders the `/ask-first` response, deduplicating by key and defaulting missing
/// `ask` fields to `true`.
pub fn parse_ask_first(raw: &Value) -> Vec<AskFirstSwitch> {
    let mut parsed: Vec<AskFirstSwitch> = Vec::new();
    let Some(items) = raw.as_array() else {
        return parsed;
    };
    for item in items {
        let Some(key) = item["key"].as_str() else {
            continue;
        };
        let Some(label) = item["label"].as_str() else {
            continue;
        };
        if parsed.iter().any(|existing| existing.key == key) {
            continue;
        }
        parsed.push(AskFirstSwitch {
            key: key.to_owned(),
            label: label.to_owned(),
            ask: item["ask"].as_bool().unwrap_or(true),
        });
    }
    parsed.sort_by_key(|item| {
        ASK_FIRST_ORDER
            .iter()
            .position(|k| *k == item.key)
            .unwrap_or(usize::MAX)
    });
    parsed
}

/// The request that saves one changed choice, as (method, path, body).
pub fn save_request(key: &str, value: &Value) -> Option<(&'static str, &'static str, Value)> {
    Some(match key {
        "alertsEnabled" => ("PUT", "/alert-settings", json!({"enabled": value})),
        "quietHoursEnabled" => (
            "PUT",
            "/alert-settings",
            json!({"quietHours": {"enabled": value}}),
        ),
        "quietHoursStart" => (
            "PUT",
            "/alert-settings",
            json!({"quietHours": {"start": value}}),
        ),
        "quietHoursEnd" => (
            "PUT",
            "/alert-settings",
            json!({"quietHours": {"end": value}}),
        ),
        "enabled" => ("PUT", "/briefing-source", json!({"enabled": value})),
        "mode" => ("PUT", "/task-creation-mode", json!({"mode": value})),
        "createTasks" | "suggestReplies" | "draftReplies" | "autoSend" => {
            ("PATCH", "/briefing-settings", json!({ key: value }))
        }
        _ => return None,
    })
}

/// The request that saves one "Ask me first" switch.
pub fn ask_first_save_request(key: &str, ask: bool) -> (&'static str, String, Value) {
    ("PUT", format!("/ask-first/{key}"), json!({"ask": ask}))
}

/// Whether a legacy `trusted_auto` draft policy still needs folding into `save_draft = false`.
pub fn needs_draft_policy_fold(policy: &Value, switches: &[AskFirstSwitch]) -> bool {
    policy["tier"].as_str() == Some("trusted_auto")
        && switches.iter().any(|s| s.key == "save_draft")
}

/// Runs the one-time `trusted_auto` draft-tier fold using the supplied request runner.
/// Turns `save_draft` off, then resets `/draft-policy` to `ask_each_time` so a later
/// toggle back on is never overwritten.
pub fn fold_draft_policy_with<F>(
    policy: &Value,
    switches: &mut [AskFirstSwitch],
    mut send: F,
) -> bool
where
    F: FnMut(&str, &str, Value) -> Result<(), ()>,
{
    if !needs_draft_policy_fold(policy, switches) {
        return false;
    }
    let (method, path, body) = ask_first_save_request("save_draft", false);
    if send(method, &path, body).is_err() {
        return false;
    }
    let _ = send("PUT", "/draft-policy", json!({"tier": "ask_each_time"}));
    for switch in switches.iter_mut() {
        if switch.key == "save_draft" {
            switch.ask = false;
        }
    }
    true
}

/// Flattens the four settings replies into one object the screen reads.
pub fn combine(alerts: &Value, source: &Value, briefing: &Value, mode: &Value) -> Value {
    let mut all = briefing["settings"].clone();
    all["alertsEnabled"] = json!(alerts["enabled"].as_bool().unwrap_or(true));
    all["quietHoursEnabled"] = json!(alerts["quietHours"]["enabled"].as_bool().unwrap_or(false));
    all["quietHoursStart"] = json!(alerts["quietHours"]["start"].as_str().unwrap_or("22:00"));
    all["quietHoursEnd"] = json!(alerts["quietHours"]["end"].as_str().unwrap_or("07:00"));
    all["enabled"] = source["enabled"].clone();
    all["mode"] = mode["mode"].clone();
    all
}
