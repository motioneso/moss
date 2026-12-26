//! The one writer of an account's quiet hours.
//!
//! Every quiet-hours edit goes through here, under one per-account lock, so a schedule is decided
//! in a single place. An account whose schedules agree edits its one Profile record. A conflict
//! keeps writing the older alert schedule and freezes Profile as unresolved. A malformed record
//! keeps the older alert behaviour.

use safety_core::db::DataContext;
use safety_core::error::ApiError;
use serde_json::{json, Map, Value};

use crate::quiet_hours::{
    alerts_side, authority, default_schedule, local_time, marker, profile_side, Authority,
    Schedule, Side, Status,
};

pub const PROFILE_KEY: &str = "quiet-hours";
const ALERTS_KEY: &str = "proactive.monitoring.v1";
const LOCALE_KEY: &str = "locale";
const MARKER: &str = "authority";

/// Where a legacy alert-settings edit of quiet hours landed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// The one quiet-hours record took the edit, so the alert record must not.
    Profile,
    /// The older alert record keeps the schedule.
    Nested,
}

/// The three saved rows a schedule depends on, read as the actor.
pub struct Read {
    pub profile: Option<Value>,
    pub profile_revision: Option<i64>,
    pub alerts: Option<Value>,
    pub locale: Option<Value>,
    known: Vec<String>,
}

impl Read {
    fn zone_ok(&self, zone: &str) -> bool {
        self.known.iter().any(|k| k.eq_ignore_ascii_case(zone))
    }

    pub fn authority(&self) -> Authority {
        authority(
            self.profile.as_ref(),
            self.alerts.as_ref(),
            self.locale.as_ref(),
            &|z| self.zone_ok(z),
        )
    }
}

/// One consistent read of the actor's three rows, without a lock.
pub async fn read(cx: &DataContext) -> Result<Read, ApiError> {
    let rows = cx
        .db()
        .query(
            "SELECT key, value_json, revision FROM app.preferences WHERE owner_user_id=$1 AND key=ANY($2)",
            &[&cx.actor_user_id(), &vec![PROFILE_KEY, ALERTS_KEY, LOCALE_KEY]],
        )
        .await?;
    let find = |key: &str| rows.iter().find(|r| r.get::<_, String>(0) == key);
    let value = |key: &str| find(key).map(|r| r.get::<_, Value>(1));
    let (profile, alerts, locale) = (value(PROFILE_KEY), value(ALERTS_KEY), value(LOCALE_KEY));
    let mut zones: Vec<String> = Vec::new();
    for v in [&profile, &locale].into_iter().flatten() {
        if let Some(z) = v.get("timezone").and_then(Value::as_str) {
            zones.push(z.to_lowercase());
        }
    }
    let known: Vec<String> = cx
        .db()
        .query(
            "SELECT name FROM pg_timezone_names
              WHERE lower(name)=ANY($1) AND name NOT LIKE 'posix/%' AND name NOT LIKE 'right/%'",
            &[&zones],
        )
        .await?
        .iter()
        .map(|r| r.get(0))
        .collect();
    Ok(Read {
        profile_revision: find(PROFILE_KEY).map(|r| i64::from(r.get::<_, i32>(2))),
        profile,
        alerts,
        locale,
        known,
    })
}

/// Serialises every writer of the actor's quiet-hours inputs for the rest of the transaction.
pub async fn lock(cx: &DataContext) -> Result<(), ApiError> {
    cx.db()
        .execute(
            "SELECT pg_advisory_xact_lock(hashtext('quiet-hours:' || app.current_actor_user_id()))",
            &[],
        )
        .await?;
    Ok(())
}

fn record(value: Option<&Value>) -> Option<&Map<String, Value>> {
    value.and_then(Value::as_object)
}

/// The Profile record with its authority marker set or removed.
fn with_marker(value: &Map<String, Value>, marker: Option<&str>) -> Value {
    let mut next = value.clone();
    match marker {
        Some(m) => next.insert(MARKER.into(), json!(m)),
        None => next.remove(MARKER),
    };
    Value::Object(next)
}

/// The marker a Profile write stamps. A write on an unambiguous account makes Profile canonical, a
/// write on a conflict keeps it unresolved, and a write that repairs a malformed Profile is judged
/// by the state it leaves behind.
fn next_marker(before: &Read, next: &Map<String, Value>) -> Option<&'static str> {
    match before.authority().status {
        Status::Conflict => return Some("unresolved"),
        Status::Malformed => {}
        _ => return Some("canonical"),
    }
    let after = authority(
        Some(&with_marker(next, None)),
        before.alerts.as_ref(),
        before.locale.as_ref(),
        &|z| before.zone_ok(z),
    );
    match after.status {
        Status::Default | Status::Carried => Some("canonical"),
        Status::Conflict => Some("unresolved"),
        _ => None,
    }
}

/// A schedule as the old server's normaliser reads a raw Profile value.
fn normalize(value: Option<&Value>) -> Schedule {
    let Some(m) = record(value) else {
        return default_schedule();
    };
    let d = default_schedule();
    Schedule {
        enabled: m
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or(d.enabled),
        start: local_time(m.get("start")).unwrap_or(d.start),
        end: local_time(m.get("end")).unwrap_or(d.end),
        zone: m
            .get("timezone")
            .and_then(Value::as_str)
            .filter(|z| !z.is_empty() && z.chars().count() <= 100)
            .map(str::to_owned),
    }
}

fn schedule_json(s: &Schedule) -> Value {
    json!({ "enabled": s.enabled, "start": s.start, "end": s.end, "timezone": s.zone })
}

/// What the Profile screen shows: the canonical schedule, or Profile's own while unresolved.
fn displayed(before: &Read) -> Schedule {
    before
        .authority()
        .effective
        .unwrap_or_else(|| normalize(before.profile.as_ref()))
}

/// Applies a full schedule to the stored raw value. Fields that match the current value keep their
/// stored form, so an unrelated edit never rewrites them. Only newly supplied fields are checked.
fn apply_edit(
    current_raw: Option<&Value>,
    submitted: &Schedule,
    has_row: bool,
    zone_ok: &dyn Fn(&str) -> bool,
) -> Result<Map<String, Value>, ApiError> {
    let current = normalize(current_raw);
    let mut base = if has_row {
        record(current_raw).cloned().unwrap_or_default()
    } else {
        Map::new()
    };
    let zone = submitted
        .zone
        .as_deref()
        .map(str::trim)
        .filter(|z| !z.is_empty())
        .map(str::to_owned);
    let supplied_enabled = !has_row || submitted.enabled != current.enabled;
    let supplied_start = !has_row || submitted.start != current.start;
    let supplied_end = !has_row || submitted.end != current.end;
    let supplied_zone = !has_row || zone != current.zone;
    if supplied_start && local_time(Some(&json!(submitted.start))).is_none() {
        return Err(ApiError::http(400, "start must be HH:MM (00:00-23:59)"));
    }
    if supplied_end && local_time(Some(&json!(submitted.end))).is_none() {
        return Err(ApiError::http(400, "end must be HH:MM (00:00-23:59)"));
    }
    if supplied_zone && zone.as_deref().is_some_and(|z| !zone_ok(z)) {
        return Err(ApiError::http(
            400,
            "timezone must be a valid IANA time zone",
        ));
    }
    if (supplied_start || supplied_end) && submitted.start == submitted.end {
        return Err(ApiError::http(
            400,
            "Quiet hours must start and end at different times",
        ));
    }
    if supplied_enabled {
        base.insert("enabled".into(), json!(submitted.enabled));
    }
    if supplied_start {
        base.insert("start".into(), json!(submitted.start));
    }
    if supplied_end {
        base.insert("end".into(), json!(submitted.end));
    }
    if supplied_zone {
        base.insert("timezone".into(), json!(zone));
    }
    Ok(base)
}

/// Compare-and-set write of one preference. `None` inserts only when no row exists; otherwise the
/// row must still be at `expected`. Either miss is an error, as in the old server.
pub async fn upsert_with_revision(
    cx: &DataContext,
    key: &str,
    value: &Value,
    expected: Option<i64>,
) -> Result<i64, ApiError> {
    let row = match expected {
        None => {
            cx.db()
                .query_opt(
                    "INSERT INTO app.preferences(owner_user_id,key,value_json,revision,updated_at)
                     VALUES($1,$2,$3,1,now()) ON CONFLICT(owner_user_id,key) DO NOTHING RETURNING revision",
                    &[&cx.actor_user_id(), &key, value],
                )
                .await?
        }
        Some(revision) => {
            let next = (revision + 1) as i32;
            cx.db()
                .query_opt(
                    "UPDATE app.preferences SET value_json=$3, revision=$4, updated_at=now()
                      WHERE owner_user_id=$1 AND key=$2 AND revision=$5 RETURNING revision",
                    &[&cx.actor_user_id(), &key, value, &next, &(revision as i32)],
                )
                .await?
        }
    };
    row.map(|r| i64::from(r.get::<_, i32>(0)))
        .ok_or_else(|| ApiError::Internal(format!("PreferenceRevisionConflictError: {key}")))
}

/// Validates only quiet times the patch changes. Saved legacy values (equal times, loose HH:MM)
/// stay effective until the person edits them.
pub fn assert_new_times_valid(
    effective_start: &str,
    effective_end: &str,
    start: &Value,
    end: &Value,
) -> Result<(), ApiError> {
    let start_changed = start.as_str() != Some(effective_start);
    let end_changed = end.as_str() != Some(effective_end);
    if start_changed && local_time(Some(start)).is_none() {
        return Err(ApiError::http(
            400,
            "quietHours.startLocalTime must be HH:MM (00:00-23:59)",
        ));
    }
    if end_changed && local_time(Some(end)).is_none() {
        return Err(ApiError::http(
            400,
            "quietHours.endLocalTime must be HH:MM (00:00-23:59)",
        ));
    }
    if (start_changed || end_changed) && start == end {
        return Err(ApiError::http(
            400,
            "Quiet hours must start and end at different times",
        ));
    }
    Ok(())
}

/// The marker a locale write stamps first. An unmarked pair whose comparison depends on the owner
/// zone is frozen as judged under the old zone, so a zone change can neither create nor settle a
/// conflict.
fn locale_freeze_marker(before: &Read) -> Option<&'static str> {
    if !matches!(marker(before.profile.as_ref()), Ok(None)) {
        return None;
    }
    let profile = profile_side(before.profile.as_ref(), &|z| before.zone_ok(z));
    let Side::Present(profile) = profile else {
        return None;
    };
    if !matches!(alerts_side(before.alerts.as_ref()), Side::Present(_)) || profile.zone.is_none() {
        return None;
    }
    match before.authority().status {
        Status::Carried => Some("canonical"),
        Status::Conflict => Some("unresolved"),
        _ => None,
    }
}

/// Runs before any write of the owner's locale, in the same transaction. Locks the quiet-hours
/// inputs and freezes today's verdict into Profile when it depends on the owner zone.
pub async fn freeze_before_locale_write(cx: &DataContext) -> Result<(), ApiError> {
    lock(cx).await?;
    let before = read(cx).await?;
    let Some(next) = locale_freeze_marker(&before) else {
        return Ok(());
    };
    let (Some(row), Some(revision)) = (record(before.profile.as_ref()), before.profile_revision)
    else {
        return Ok(());
    };
    upsert_with_revision(
        cx,
        PROFILE_KEY,
        &with_marker(row, Some(next)),
        Some(revision),
    )
    .await?;
    Ok(())
}

/// Applies the quiet-hours part of an alert-settings PATCH under the shared lock.
pub async fn apply_legacy_patch(cx: &DataContext, patch: &Value) -> Result<Target, ApiError> {
    lock(cx).await?;
    let before = read(cx).await?;
    let auth = before.authority();
    match auth.status {
        Status::Malformed => return Ok(Target::Nested),
        Status::Conflict => {
            if let (Some(row), Some(revision)) =
                (record(before.profile.as_ref()), before.profile_revision)
            {
                let frozen = with_marker(row, Some("unresolved"));
                if Some(&frozen) != before.profile.as_ref() {
                    upsert_with_revision(cx, PROFILE_KEY, &frozen, Some(revision)).await?;
                }
            }
            return Ok(Target::Nested);
        }
        _ => {}
    }

    let current = displayed(&before);
    let submitted = patch.as_object().cloned().unwrap_or_default();
    if submitted.get("enabled").is_some_and(|v| !v.is_boolean()) {
        return Err(ApiError::http(
            400,
            "quietHours.enabled must be true or false",
        ));
    }
    let start = submitted
        .get("startLocalTime")
        .cloned()
        .unwrap_or_else(|| json!(current.start));
    let end = submitted
        .get("endLocalTime")
        .cloned()
        .unwrap_or_else(|| json!(current.end));
    assert_new_times_valid(&current.start, &current.end, &start, &end)?;
    let next = Schedule {
        enabled: submitted
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or(current.enabled),
        start: start.as_str().unwrap_or_default().to_owned(),
        end: end.as_str().unwrap_or_default().to_owned(),
        zone: current.zone.clone(),
    };

    // A schedule carried from the alert settings is the current value, so only the fields the caller
    // changes are checked and a legacy equal-time window survives an unrelated edit.
    let carried = before.profile.is_none() && auth.status == Status::Carried;
    let carried_raw = auth.effective.as_ref().map(schedule_json);
    let current_raw = if carried {
        carried_raw.as_ref()
    } else {
        before.profile.as_ref()
    };
    let edit = apply_edit(
        current_raw,
        &next,
        before.profile.is_some() || carried,
        &|z| before.zone_ok(z),
    )?;
    let marker = next_marker(&before, &edit);
    let value = with_marker(&edit, marker);
    if before.profile.is_some() && Some(&value) == before.profile.as_ref() {
        return Ok(Target::Profile);
    }
    upsert_with_revision(cx, PROFILE_KEY, &value, before.profile_revision).await?;
    Ok(Target::Profile)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(_: &str) -> bool {
        true
    }
    fn sched(enabled: bool, start: &str, end: &str) -> Schedule {
        Schedule {
            enabled,
            start: start.into(),
            end: end.into(),
            zone: None,
        }
    }

    #[test]
    fn a_first_edit_writes_every_field() {
        let m = apply_edit(None, &sched(true, "22:30", "06:00"), false, &all).unwrap();
        assert_eq!(
            Value::Object(m),
            json!({"enabled":true,"start":"22:30","end":"06:00","timezone":null})
        );
    }

    #[test]
    fn an_unrelated_edit_keeps_a_stored_legacy_value() {
        let raw = json!({"enabled":false,"start":"22:00","end":"22:00"});
        let m = apply_edit(Some(&raw), &sched(true, "22:00", "22:00"), true, &all).unwrap();
        assert_eq!(m["enabled"], json!(true));
        assert_eq!(m["end"], json!("22:00"));
    }

    #[test]
    fn a_new_equal_pair_is_refused() {
        let raw = json!({"enabled":true,"start":"22:00","end":"07:00"});
        let e = apply_edit(Some(&raw), &sched(true, "08:00", "08:00"), true, &all).unwrap_err();
        assert!(matches!(e, ApiError::Http { status: 400, .. }));
    }

    #[test]
    fn marker_follows_the_state_before_the_write() {
        let before = |profile: Option<Value>, alerts: Option<Value>| Read {
            profile,
            profile_revision: None,
            alerts,
            locale: None,
            known: vec![],
        };
        let next = json!({"enabled":true,"start":"22:00","end":"07:00"});
        let next = next.as_object().unwrap();
        assert_eq!(next_marker(&before(None, None), next), Some("canonical"));
        let profile = json!({"enabled":true,"start":"21:00","end":"07:00"});
        let alerts = json!({"version":1,"quietHours":{"enabled":true,"startLocalTime":"22:00","endLocalTime":"06:00"}});
        assert_eq!(
            next_marker(&before(Some(profile), Some(alerts)), next),
            Some("unresolved")
        );
    }

    #[test]
    fn times_are_checked_only_when_changed() {
        assert!(assert_new_times_valid("22:00", "22:00", &json!("22:00"), &json!("22:00")).is_ok());
        assert!(
            assert_new_times_valid("22:00", "07:00", &json!("25:00"), &json!("07:00")).is_err()
        );
        assert!(assert_new_times_valid("22:00", "07:00", &json!(null), &json!("07:00")).is_err());
        assert!(
            assert_new_times_valid("22:00", "07:00", &json!("08:00"), &json!("08:00")).is_err()
        );
    }
}
