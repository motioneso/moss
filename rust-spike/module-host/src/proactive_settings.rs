//! `GET` and `PATCH /api/me/proactive-monitoring-settings`.
//!
//! The alert record lives in `app.preferences`. A PATCH is partial and merges into the latest
//! record under a row lock, and each write checks the record's revision. Quiet hours go through the
//! one quiet-hours writer first. The caller rebuilds the account's scan schedules after the commit
//! when `Outcome::reconcile` is set.

use safety_core::db::DataContext;
use safety_core::error::ApiError;
use serde_json::{json, Map, Value};
use usefulness_rules::proactive::{self as rules, PreferenceError, Saved};

use crate::quiet_hours_write::{self as quiet, Target};

const KEY: &str = "proactive.monitoring.v1";
const MAX_WRITE_ATTEMPTS: usize = 3;
const CONFLICT: &str = "Alert settings changed while saving. Reload and try again.";
const NEEDS_RECOVERY: &str = "Saved alert preference needs recovery";
const ALLOWED: [&str; 5] = [
    "automaticEmailAlerts",
    "enabled",
    "sources",
    "dailyCardCap",
    "quietHours",
];

pub struct Outcome {
    pub status: u16,
    pub body: Value,
    /// The caller should rebuild the account's scan schedules once the transaction commits.
    pub reconcile: bool,
}

async fn now_iso(cx: &DataContext) -> Result<String, ApiError> {
    Ok(cx
        .db()
        .query_one(
            "SELECT to_char(now() AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')",
            &[],
        )
        .await?
        .get(0))
}

/// The stored record and its revision. `None` when no row exists.
async fn stored(cx: &DataContext, for_update: bool) -> Result<Option<(Value, i64)>, ApiError> {
    let sql = format!(
        "SELECT value_json, revision FROM app.preferences WHERE owner_user_id=$1 AND key=$2{}",
        if for_update { " FOR UPDATE" } else { "" }
    );
    Ok(cx
        .db()
        .query_opt(&sql, &[&cx.actor_user_id(), &KEY])
        .await?
        .map(|r| (r.get::<_, Value>(0), i64::from(r.get::<_, i32>(1)))))
}

/// The settings reply: the saved preference over the defaults, the email choice, and the one
/// quiet-hours schedule when a single one governs.
fn response(saved: &Saved, quiet: &quiet::Read) -> Value {
    let mut preference = rules::effective(saved);
    let map = preference.as_object_mut().expect("preference is an object");
    map.insert(
        "automaticEmailAlerts".into(),
        json!(rules::automatic_email_alerts(saved)),
    );
    if let Some(s) = quiet.authority().effective {
        map.insert(
            "quietHours".into(),
            json!({ "enabled": s.enabled, "startLocalTime": s.start, "endLocalTime": s.end }),
        );
    }
    json!({ "settings": preference })
}

/// `GET`. A first read saves the default email choice, so the answer is always a saved record.
pub async fn get(cx: &DataContext) -> Result<Outcome, ApiError> {
    let now = now_iso(cx).await?;
    cx.db()
        .execute(
            "INSERT INTO app.preferences(owner_user_id,key,value_json,updated_at) VALUES($1,$2,$3,now())
             ON CONFLICT(owner_user_id,key) DO NOTHING",
            &[
                &cx.actor_user_id(),
                &KEY,
                &json!({ "version": 1, "automaticEmailAlerts": true, "updatedAt": now }),
            ],
        )
        .await?;
    let saved = rules::saved_from(stored(cx, false).await?.as_ref().map(|(v, _)| v));
    if !matches!(saved, Saved::Parsed(_)) {
        return Err(ApiError::http(409, NEEDS_RECOVERY));
    }
    let read = quiet::read(cx).await?;
    Ok(Outcome {
        status: 200,
        body: response(&saved, &read),
        reconcile: true,
    })
}

fn object_of(value: Option<&Value>) -> Map<String, Value> {
    value
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

/// What `{...value}` copies in the old server: an object's fields, a string's characters, an
/// array's items.
fn spread(value: &Value) -> Map<String, Value> {
    match value {
        Value::Object(m) => m.clone(),
        Value::String(s) => s
            .chars()
            .enumerate()
            .map(|(i, c)| (i.to_string(), json!(c.to_string())))
            .collect(),
        Value::Array(a) => a
            .iter()
            .enumerate()
            .map(|(i, v)| (i.to_string(), v.clone()))
            .collect(),
        _ => Map::new(),
    }
}

/// What `Object.entries(value)` lists.
fn entries(value: &Value) -> Vec<(String, Value)> {
    spread(value).into_iter().collect()
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => false,
        Value::String(s) => !s.is_empty(),
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        _ => true,
    }
}

fn merge(current: Option<&Map<String, Value>>, patch: &Map<String, Value>, now: &str) -> Value {
    let mut next = current
        .cloned()
        .unwrap_or_else(|| Map::from_iter([("version".to_owned(), json!(1))]));
    let current_sources = object_of(current.and_then(|c| c.get("sources")));
    let current_quiet = object_of(current.and_then(|c| c.get("quietHours")));
    next.extend(patch.clone());
    if let Some(sources) = patch.get("sources").filter(|v| truthy(v)) {
        let mut merged = current_sources.clone();
        for (name, value) in entries(sources) {
            let mut one = object_of(current_sources.get(&name));
            one.extend(object_of(Some(&value)));
            merged.insert(name, Value::Object(one));
        }
        next.insert("sources".into(), Value::Object(merged));
    }
    if let Some(quiet) = patch.get("quietHours").filter(|v| truthy(v)) {
        let mut merged = current_quiet;
        merged.extend(spread(quiet));
        next.insert("quietHours".into(), Value::Object(merged));
    }
    next.insert("updatedAt".into(), json!(now));
    Value::Object(next)
}

/// The row lock serialises concurrent patches. The retry only covers a concurrent first insert of
/// an absent row, and every attempt merges into the latest record.
async fn patch_alert_record(
    cx: &DataContext,
    patch: &Map<String, Value>,
) -> Result<Saved, ApiError> {
    for _ in 0..MAX_WRITE_ATTEMPTS {
        let current = stored(cx, true).await?;
        let parsed = match &current {
            Some((raw, _)) => Some(
                rules::parse_preference(raw).ok_or_else(|| ApiError::http(409, NEEDS_RECOVERY))?,
            ),
            None => None,
        };
        if let Some(submitted) = patch.get("quietHours") {
            let submitted = submitted.as_object().cloned().unwrap_or_default();
            let default = rules::default_preference();
            let effective = parsed.as_ref().map(|p| &p.value).unwrap_or(&default);
            let current_start = effective["quietHours"]["startLocalTime"]
                .as_str()
                .unwrap_or_default();
            let current_end = effective["quietHours"]["endLocalTime"]
                .as_str()
                .unwrap_or_default();
            let start = submitted
                .get("startLocalTime")
                .cloned()
                .unwrap_or_else(|| json!(current_start));
            let end = submitted
                .get("endLocalTime")
                .cloned()
                .unwrap_or_else(|| json!(current_end));
            quiet::assert_new_times_valid(current_start, current_end, &start, &end)?;
        }
        let now = now_iso(cx).await?;
        let raw = current.as_ref().and_then(|(v, _)| v.as_object());
        let value = merge(raw, patch, &now);
        // The old server parses the merged record before writing it: a structural fault is a 500,
        // a bad field a 400 with its own message.
        match rules::parse_preference_checked(&value) {
            Ok(_) => {}
            Err(PreferenceError::Invalid(message)) => return Err(ApiError::http(400, message)),
            Err(PreferenceError::Malformed) => {
                return Err(ApiError::Internal("malformed preference".into()))
            }
        }
        let expected = current.as_ref().map(|(_, r)| *r);
        match quiet::upsert_with_revision(cx, KEY, &value, expected).await {
            Ok(_) => return Ok(rules::saved_from(Some(&value))),
            Err(ApiError::Internal(detail))
                if detail.starts_with("PreferenceRevisionConflictError") => {}
            Err(other) => return Err(other),
        }
    }
    Err(ApiError::http(409, CONFLICT))
}

/// `PATCH`. The body is a partial record; unknown fields are refused.
pub async fn patch(cx: &DataContext, body: &Value) -> Result<Outcome, ApiError> {
    let Some(map) = body.as_object() else {
        return Err(ApiError::http(
            400,
            "Proactive monitoring settings request is invalid",
        ));
    };
    let unknown: Vec<&str> = map
        .keys()
        .map(String::as_str)
        .filter(|k| !ALLOWED.contains(k))
        .collect();
    if !unknown.is_empty() {
        return Err(ApiError::http(
            400,
            format!("Unknown fields: {}", unknown.join(", ")),
        ));
    }
    let mut nested = map.clone();
    if let Some(quiet_patch) = map.get("quietHours") {
        if quiet::apply_legacy_patch(cx, quiet_patch).await? == Target::Profile {
            nested.remove("quietHours");
        }
    }
    let updated = if nested.is_empty() {
        match stored(cx, false).await? {
            None => None,
            Some((raw, _)) => match rules::saved_from(Some(&raw)) {
                Saved::Malformed => return Err(ApiError::http(409, NEEDS_RECOVERY)),
                saved => Some(saved),
            },
        }
    } else {
        Some(patch_alert_record(cx, &nested).await?)
    };
    let read = quiet::read(cx).await?;
    let saved = updated.clone().unwrap_or(Saved::Missing);
    Ok(Outcome {
        status: 200,
        body: response(&saved, &read),
        reconcile: updated.is_some(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_patch_merges_into_the_stored_record_and_stamps_the_time() {
        let current = json!({"version":1,"enabled":true,"sources":{"tasks":{"enabled":false,"dailyCardCap":3}}});
        let patch = json!({"sources":{"tasks":{"enabled":true}}});
        let merged = merge(
            current.as_object(),
            patch.as_object().unwrap(),
            "2026-12-07T00:00:00.000Z",
        );
        assert_eq!(merged["enabled"], json!(true));
        assert_eq!(
            merged["sources"]["tasks"],
            json!({"enabled":true,"dailyCardCap":3})
        );
        assert_eq!(merged["updatedAt"], json!("2026-12-07T00:00:00.000Z"));
    }

    #[test]
    fn a_first_patch_starts_from_version_one() {
        let patch = json!({"enabled":true});
        let merged = merge(None, patch.as_object().unwrap(), "t");
        assert_eq!(merged["version"], json!(1));
    }

    #[test]
    fn a_text_in_place_of_sources_becomes_unknown_sources() {
        let patch = json!({"sources":"ab"});
        let merged = merge(None, patch.as_object().unwrap(), "t");
        assert_eq!(merged["sources"], json!({"0":{}, "1":{}}));
        let err = rules::parse_preference_checked(&merged).unwrap_err();
        assert_eq!(
            err,
            PreferenceError::Invalid("Unknown sources: 0, 1".into())
        );
    }

    #[test]
    fn messages_follow_the_old_check_order() {
        let bad = |v: Value| rules::parse_preference_checked(&v).unwrap_err();
        let base = json!({"version":1,"updatedAt":"t","dailyCardCap":30});
        assert_eq!(
            bad(base),
            PreferenceError::Invalid("Invalid preference: dailyCardCap must be 1\u{2013}20".into())
        );
        assert_eq!(
            bad(json!({"version":1,"nope":1})),
            PreferenceError::Invalid("Unknown preference keys: nope".into())
        );
        assert_eq!(bad(json!({"version":2})), PreferenceError::Malformed);
    }
}
