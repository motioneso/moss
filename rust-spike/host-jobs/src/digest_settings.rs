//! The digest setting's read and save, with the old route's shapes and messages.
//!
//! Ported from the digest routes in `packages/settings/src/notification-preferences-routes.ts`.
//! The request check follows Fastify's default Ajv behaviour: values coerce to the schema type,
//! unknown fields are dropped, and messages use Ajv's wording.

use moss_platform_contracts::Error;
use safety_core::db::DataContext;
use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::chat_jobs::db;
use crate::digest_job::{Preference, PREFERENCE_KEY};

/// Why the digest cannot be turned on, in the old route's words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unavailable {
    NoEmailConnector,
    NoEnabledModules,
}

impl Unavailable {
    pub fn code(self) -> &'static str {
        match self {
            Self::NoEmailConnector => "no_email_connector",
            Self::NoEnabledModules => "no_enabled_modules",
        }
    }

    pub fn refusal(self) -> &'static str {
        match self {
            Self::NoEnabledModules => "Enable at least one notification module first",
            Self::NoEmailConnector => "Connect an email account first",
        }
    }
}

/// The reply body for a digest setting, shaped as `NotificationDigestPreferenceDto`.
pub fn dto(preference: &Preference, unavailable: Option<Unavailable>) -> Value {
    let text =
        |name: &str, fallback: &str| match preference.schedule.get(name).and_then(Value::as_str) {
            Some(s) if !s.is_empty() => s.to_owned(),
            _ => fallback.to_owned(),
        };
    let mut schedule = Map::new();
    schedule.insert(
        "targetTime".into(),
        json!(match preference
            .schedule
            .get("targetTime")
            .and_then(Value::as_str)
        {
            Some(s) => s.to_owned(),
            None => "07:00".to_owned(),
        }),
    );
    schedule.insert("timezone".into(), json!(text("timezone", "UTC")));
    if let Some(day) = preference
        .schedule
        .get("dayOfWeek")
        .filter(|v| v.is_number())
    {
        schedule.insert("dayOfWeek".into(), day.clone());
    }
    json!({
        "enabled": preference.enabled,
        "cadence": if preference.weekly { "weekly" } else { "daily" },
        "scheduleMetadata": schedule,
        "available": unavailable.is_none(),
        "unavailableReason": unavailable.map(Unavailable::code),
    })
}

/// A checked save request.
#[derive(Debug, PartialEq)]
pub struct Put {
    pub enabled: bool,
    pub weekly: bool,
    pub schedule: Map<String, Value>,
}

const TIME_PATTERN: &str = "^([01]\\d|2[0-3]):[0-5]\\d$";

fn time_ok(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 5
        && b[2] == b':'
        && [0, 1, 3, 4].iter().all(|&i| b[i].is_ascii_digit())
        && matches!((b[0], b[1]), (b'0' | b'1', _) | (b'2', b'0'..=b'3'))
        && b[3] <= b'5'
}

fn object<'a>(value: &'a Value, at: &str) -> Result<&'a Map<String, Value>, String> {
    value
        .as_object()
        .ok_or_else(|| format!("{at} must be object"))
}

fn required(map: &Map<String, Value>, name: &str, at: &str) -> Result<(), String> {
    if map.contains_key(name) {
        Ok(())
    } else {
        Err(format!("{at} must have required property '{name}'"))
    }
}

fn coerce_boolean(value: &Value, at: &str) -> Result<bool, String> {
    match value {
        Value::Bool(b) => Ok(*b),
        Value::String(s) if s == "true" => Ok(true),
        Value::String(s) if s == "false" => Ok(false),
        Value::Number(n) if n.as_f64() == Some(1.0) => Ok(true),
        Value::Number(n) if n.as_f64() == Some(0.0) => Ok(false),
        Value::Null => Ok(false),
        _ => Err(format!("{at} must be boolean")),
    }
}

fn coerce_string(value: &Value, at: &str) -> Result<String, String> {
    match value {
        Value::String(s) => Ok(s.clone()),
        Value::Number(n) => Ok(n.to_string()),
        Value::Bool(b) => Ok(b.to_string()),
        Value::Null => Ok(String::new()),
        _ => Err(format!("{at} must be string")),
    }
}

fn coerce_day(value: &Value, at: &str) -> Result<i64, String> {
    let number = match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) if !s.trim().is_empty() => s.trim().parse::<f64>().ok(),
        Value::Bool(b) => Some(f64::from(u8::from(*b))),
        Value::Null => Some(0.0),
        _ => None,
    };
    let Some(n) = number.filter(|n| n.fract() == 0.0) else {
        return Err(format!("{at} must be integer"));
    };
    if n < 0.0 {
        return Err(format!("{at} must be >= 0"));
    }
    if n > 6.0 {
        return Err(format!("{at} must be <= 6"));
    }
    Ok(n as i64)
}

/// Checks a save request the way the old route's schema did.
pub fn parse_put(body: &Value) -> Result<Put, String> {
    let root = object(body, "body")?;
    required(root, "digest", "body")?;
    let digest = object(&root["digest"], "body/digest")?;
    for name in ["enabled", "cadence", "scheduleMetadata"] {
        required(digest, name, "body/digest")?;
    }
    let enabled = coerce_boolean(&digest["enabled"], "body/digest/enabled")?;
    let cadence = coerce_string(&digest["cadence"], "body/digest/cadence")?;
    let weekly = match cadence.as_str() {
        "daily" => false,
        "weekly" => true,
        _ => return Err("body/digest/cadence must be equal to one of the allowed values".into()),
    };
    let at = "body/digest/scheduleMetadata";
    let meta = object(&digest["scheduleMetadata"], at)?;
    for name in ["targetTime", "timezone"] {
        required(meta, name, at)?;
    }
    let time = coerce_string(&meta["targetTime"], &format!("{at}/targetTime"))?;
    if !time_ok(&time) {
        return Err(format!(
            "{at}/targetTime must match pattern \"{TIME_PATTERN}\""
        ));
    }
    let zone = coerce_string(&meta["timezone"], &format!("{at}/timezone"))?;
    if zone.is_empty() {
        return Err(format!(
            "{at}/timezone must NOT have fewer than 1 characters"
        ));
    }
    if zone.chars().count() > 100 {
        return Err(format!(
            "{at}/timezone must NOT have more than 100 characters"
        ));
    }
    let mut schedule = Map::new();
    schedule.insert("targetTime".into(), json!(time));
    schedule.insert("timezone".into(), json!(zone));
    if let Some(day) = meta.get("dayOfWeek") {
        schedule.insert(
            "dayOfWeek".into(),
            json!(coerce_day(day, &format!("{at}/dayOfWeek"))?),
        );
    }
    Ok(Put {
        enabled,
        weekly,
        schedule,
    })
}

impl Put {
    /// The saved setting after this save: new choices, the old send history.
    pub fn apply(self, existing: &Preference) -> Preference {
        Preference {
            enabled: self.enabled,
            import_hold: existing.import_hold,
            weekly: self.weekly,
            schedule: self.schedule,
            last_sent_at: existing.last_sent_at,
            last_sent_id: existing.last_sent_id.clone(),
        }
    }
}

/// Writes the setting inside the caller's data context.
pub async fn write_preference(cx: &DataContext, preference: &Preference) -> Result<(), Error> {
    cx.db()
        .execute(
            "INSERT INTO app.preferences(owner_user_id, key, value_json, updated_at)
             VALUES (app.current_actor_user_id(), $1, $2, now())
             ON CONFLICT (owner_user_id, key)
             DO UPDATE SET value_json = EXCLUDED.value_json, revision = app.preferences.revision + 1, updated_at = now()",
            &[&PREFERENCE_KEY, &preference.to_saved()],
        )
        .await
        .map_err(db)?;
    Ok(())
}

/// Whether this person has turned the module's notifications off. Missing means on.
pub async fn module_on(cx: &DataContext, owner: Uuid, module: &str) -> Result<bool, Error> {
    crate::push_jobs::module_enabled(cx, owner, module).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(cadence: &str, time: &str) -> Value {
        json!({"digest":{"enabled":true,"cadence":cadence,"scheduleMetadata":{"targetTime":time,"timezone":"Europe/Paris","extra":1}}})
    }

    #[test]
    fn a_good_request_is_kept_and_unknown_fields_are_dropped() {
        let put = parse_put(&body("weekly", "08:30")).unwrap();
        assert!(put.enabled && put.weekly);
        assert_eq!(put.schedule.get("extra"), None);
        assert_eq!(put.schedule["timezone"], "Europe/Paris");
    }

    #[test]
    fn bad_requests_get_the_old_wording() {
        assert_eq!(
            parse_put(&json!({})).unwrap_err(),
            "body must have required property 'digest'"
        );
        assert_eq!(
            parse_put(&body("monthly", "08:30")).unwrap_err(),
            "body/digest/cadence must be equal to one of the allowed values"
        );
        assert_eq!(
            parse_put(&body("daily", "25:00")).unwrap_err(),
            "body/digest/scheduleMetadata/targetTime must match pattern \"^([01]\\d|2[0-3]):[0-5]\\d$\""
        );
        let mut day = body("weekly", "08:30");
        day["digest"]["scheduleMetadata"]["dayOfWeek"] = json!(7);
        assert_eq!(
            parse_put(&day).unwrap_err(),
            "body/digest/scheduleMetadata/dayOfWeek must be <= 6"
        );
    }

    #[test]
    fn the_time_check_matches_the_old_pattern() {
        for good in ["00:00", "07:00", "19:59", "23:59"] {
            assert!(time_ok(good), "{good}");
        }
        for bad in ["24:00", "7:00", "07:60", "07-00", "ab:cd", "07:000"] {
            assert!(!time_ok(bad), "{bad}");
        }
    }

    #[test]
    fn a_save_keeps_the_send_history() {
        let existing = Preference {
            enabled: false,
            import_hold: true,
            weekly: false,
            schedule: Map::new(),
            last_sent_at: Some("2026-01-02T03:04:05.678Z".parse().unwrap()),
            last_sent_id: Some("x".into()),
        };
        let next = parse_put(&body("daily", "07:00")).unwrap().apply(&existing);
        assert_eq!(next.last_sent_at, existing.last_sent_at);
        assert!(
            next.import_hold,
            "a settings save cannot resolve an uncertain imported send"
        );
        assert_eq!(next.last_sent_id.as_deref(), Some("x"));
    }

    #[test]
    fn the_reply_names_why_it_is_unavailable() {
        let p = Preference::from_saved(None);
        let v = dto(&p, Some(Unavailable::NoEmailConnector));
        assert_eq!(v["available"], false);
        assert_eq!(v["unavailableReason"], "no_email_connector");
        assert_eq!(
            v["scheduleMetadata"],
            json!({"targetTime":"07:00","timezone":"UTC"})
        );
    }
}
