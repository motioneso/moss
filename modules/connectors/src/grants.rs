//! Per-account Email and Calendar grants. A missing preference means granted.
use crate::{kv, Error, Result};
use moss_module_sdk::Host;
use serde_json::{json, Value};

pub const EMAIL_SCOPES: [&str; 6] = [
    "https://www.googleapis.com/auth/gmail.modify",
    "https://www.googleapis.com/auth/gmail.readonly",
    "https://mail.google.com/",
    "gmail",
    "gmail.readonly",
    "email.read",
];
pub const CALENDAR_SCOPES: [&str; 4] = [
    "https://www.googleapis.com/auth/calendar",
    "https://www.googleapis.com/auth/calendar.readonly",
    "calendar",
    "calendar.readonly",
];

pub fn key(account_id: &str) -> String {
    format!("connector.{account_id}.feature_grants")
}

/// A stored value that is missing or not an object grants every feature.
pub fn is_granted(stored: &Value, feature: &str) -> bool {
    match stored.as_object() {
        None => true,
        Some(object) => object.get(feature) == Some(&Value::Bool(true)),
    }
}

fn has_any(scopes: &[String], wanted: &[&str]) -> bool {
    scopes.iter().any(|scope| wanted.contains(&scope.as_str()))
}

/// A feature is effective only when the account holds the scope and the grant is on.
pub fn effective(scopes: &[String], stored: &Value) -> Value {
    json!({
        "email": has_any(scopes, &EMAIL_SCOPES) && is_granted(stored, "email"),
        "calendar": has_any(scopes, &CALENDAR_SCOPES) && is_granted(stored, "calendar"),
    })
}

/// The value written back after a PUT: stored grants merged with the request.
pub fn merged(stored: &Value, email: Option<bool>, calendar: Option<bool>) -> Value {
    json!({
        "email": email.unwrap_or_else(|| is_granted(stored, "email")),
        "calendar": calendar.unwrap_or_else(|| is_granted(stored, "calendar")),
    })
}

/// Ids of the caller's active accounts whose feature is effective: the account holds the scope
/// and the saved grant is on. Revoked and errored accounts never count. Another module's scan
/// asks this instead of reading the accounts table.
pub fn granted_accounts(host: &impl Host, feature: &str) -> Result<Value> {
    if feature != "email" && feature != "calendar" {
        return Err(Error::new(400, "feature must be email or calendar"));
    }
    let setup = kv(host, "get", "connectors.context-setup", json!({}))?;
    let ids: Vec<Value> = setup["accounts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|a| a["status"] == "active")
        .filter(|a| {
            let scopes: Vec<String> = a["scopes"]
                .as_array()
                .map(|s| {
                    s.iter()
                        .filter_map(|s| s.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            let stored = a["id"]
                .as_str()
                .map_or(&Value::Null, |id| &setup["grants"][id]);
            effective(&scopes, stored)[feature] == true
        })
        .map(|a| a["id"].clone())
        .collect();
    Ok(json!({ "accountIds": ids }))
}
