//! The one quiet-hours schedule an account follows, read from its preferences.
//!
//! Mirrors the settings module's authority rules. A Profile schedule governs when it is marked
//! canonical, when no older alert schedule exists, or when both mean the same thing. A conflict
//! or a malformed value means no deferral, as in the Node server.
use anyhow::Result;
use safety_core::db::DataContext;
use serde_json::Value;
use uuid::Uuid;

const PROFILE_KEY: &str = "quiet-hours";
const ALERTS_KEY: &str = "proactive.monitoring.v1";
const LOCALE_KEY: &str = "locale";
const DEFAULT_ZONE: &str = "America/Los_Angeles";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    pub start: String,
    pub end: String,
    pub zone: String,
}

/// One saved schedule. `zone` is its own time zone, when it names one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schedule {
    pub enabled: bool,
    pub start: String,
    pub end: String,
    pub zone: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Absent,
    Malformed,
    Present(Schedule),
}

pub(crate) fn local_time(value: Option<&Value>) -> Option<String> {
    let text = value?.as_str()?;
    let b = text.as_bytes();
    let ok = b.len() == 5
        && b[2] == b':'
        && matches!(
            (b[0], b[1]),
            (b'0' | b'1', b'0'..=b'9') | (b'2', b'0'..=b'3')
        )
        && matches!(b[3], b'0'..=b'5')
        && b[4].is_ascii_digit();
    ok.then(|| text.to_owned())
}

pub(crate) fn profile_side(value: Option<&Value>, zone_ok: &dyn Fn(&str) -> bool) -> Side {
    let Some(value) = value.filter(|v| !v.is_null()) else {
        return Side::Absent;
    };
    let Some(map) = value.as_object() else {
        return Side::Malformed;
    };
    let (Some(enabled), Some(start), Some(end)) = (
        map.get("enabled").and_then(Value::as_bool),
        local_time(map.get("start")),
        local_time(map.get("end")),
    ) else {
        return Side::Malformed;
    };
    let zone = match map.get("timezone") {
        None | Some(Value::Null) => None,
        Some(Value::String(z)) if z.is_empty() => None,
        Some(Value::String(z)) if zone_ok(z) => Some(z.clone()),
        Some(_) => return Side::Malformed,
    };
    Side::Present(Schedule {
        enabled,
        start,
        end,
        zone,
    })
}

/// The alert record's schedule, read as the old server reads it: the whole record is parsed over
/// its defaults, and a record that fails to parse is malformed.
pub(crate) fn alerts_side(value: Option<&Value>) -> Side {
    let Some(value) = value.filter(|v| !v.is_null()) else {
        return Side::Absent;
    };
    let Some(saved) = usefulness_rules::proactive::parse_preference(value) else {
        return Side::Malformed;
    };
    if !value
        .as_object()
        .is_some_and(|m| m.contains_key("quietHours"))
    {
        return Side::Absent;
    }
    let quiet = &saved.value["quietHours"];
    let (Some(start), Some(end)) = (
        local_time(quiet.get("startLocalTime")),
        local_time(quiet.get("endLocalTime")),
    ) else {
        return Side::Malformed;
    };
    Side::Present(Schedule {
        enabled: quiet
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        start,
        end,
        zone: None,
    })
}

/// What the account's saved schedules say about quiet hours.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolved {
    /// One schedule governs and is on.
    Window(Window),
    /// One schedule governs and is off, or nothing is saved.
    Off,
    /// The schedules conflict or one is malformed, so no single schedule governs. The zone is the
    /// owner's, for callers that keep following an older alert schedule.
    Unresolved { zone: String },
}

/// How the Profile schedule and the older alert schedule relate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Default,
    Carried,
    Canonical,
    Conflict,
    Malformed,
}

/// The classification of an account's saved schedules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Authority {
    pub status: Status,
    /// The one schedule every reader follows, even when it is off; `None` while unresolved.
    pub effective: Option<Schedule>,
    pub owner_zone: String,
    /// The alert record's own schedule, which alert workers follow while unresolved.
    pub alerts: Option<Schedule>,
}

/// What an account follows when nothing is saved.
pub fn default_schedule() -> Schedule {
    Schedule {
        enabled: false,
        start: "22:00".into(),
        end: "07:00".into(),
        zone: None,
    }
}

pub(crate) fn owner_zone(locale: Option<&Value>, zone_ok: &dyn Fn(&str) -> bool) -> String {
    locale
        .and_then(|v| v.get("timezone"))
        .and_then(Value::as_str)
        .filter(|z| z.len() <= 100 && zone_ok(z))
        .unwrap_or(DEFAULT_ZONE)
        .to_owned()
}

/// The marker on a Profile record: `Ok(None)` when absent, `Err` when present but not valid.
pub(crate) fn marker(profile: Option<&Value>) -> Result<Option<&str>, ()> {
    match profile
        .and_then(Value::as_object)
        .and_then(|m| m.get("authority"))
    {
        None => Ok(None),
        Some(Value::String(s)) if s == "canonical" || s == "unresolved" => Ok(Some(s.as_str())),
        Some(_) => Err(()),
    }
}

pub fn authority(
    profile: Option<&Value>,
    alerts: Option<&Value>,
    locale: Option<&Value>,
    zone_ok: &dyn Fn(&str) -> bool,
) -> Authority {
    let owner = owner_zone(locale, zone_ok);
    let alerts_side = alerts_side(alerts);
    let alerts_schedule = match &alerts_side {
        Side::Present(a) => Some(a.clone()),
        _ => None,
    };
    let done = |status, effective: Option<Schedule>| Authority {
        status,
        effective,
        owner_zone: owner.clone(),
        alerts: alerts_schedule.clone(),
    };
    let Ok(marker) = marker(profile) else {
        return done(Status::Malformed, None);
    };
    let profile = profile_side(profile, zone_ok);
    match (marker, profile, alerts_side) {
        (_, Side::Malformed, _) => done(Status::Malformed, None),
        (Some("canonical"), Side::Present(p), _) => done(Status::Canonical, Some(p)),
        (Some("unresolved"), ..) => done(Status::Conflict, None),
        (_, _, Side::Malformed) => done(Status::Malformed, None),
        (_, Side::Absent, Side::Absent) => done(Status::Default, Some(default_schedule())),
        (_, Side::Absent, Side::Present(a)) => done(Status::Carried, Some(a)),
        (_, Side::Present(p), Side::Absent) => done(Status::Carried, Some(p)),
        (_, Side::Present(p), Side::Present(a)) => {
            let same = p.enabled == a.enabled
                && p.start == a.start
                && p.end == a.end
                && p.zone.as_deref().unwrap_or(&owner) == owner;
            if same {
                done(Status::Carried, Some(p))
            } else {
                done(Status::Conflict, None)
            }
        }
    }
}

pub(crate) fn resolve(
    profile: Option<&Value>,
    alerts: Option<&Value>,
    locale: Option<&Value>,
    zone_ok: &dyn Fn(&str) -> bool,
) -> Resolved {
    let a = authority(profile, alerts, locale, zone_ok);
    match a.effective {
        None => Resolved::Unresolved { zone: a.owner_zone },
        Some(s) if !s.enabled => Resolved::Off,
        Some(s) => Resolved::Window(Window {
            zone: s.zone.unwrap_or(a.owner_zone),
            start: s.start,
            end: s.end,
        }),
    }
}

/// The window alerts are held back in, or `None` when nothing is deferred.
#[cfg(test)]
pub(crate) fn classify(
    profile: Option<&Value>,
    alerts: Option<&Value>,
    locale: Option<&Value>,
    zone_ok: &dyn Fn(&str) -> bool,
) -> Option<Window> {
    match resolve(profile, alerts, locale, zone_ok) {
        Resolved::Window(w) => Some(w),
        _ => None,
    }
}

/// The three saved rows and the zones the database knows, read as the actor.
pub struct Saved {
    pub profile: Option<Value>,
    pub alerts: Option<Value>,
    pub locale: Option<Value>,
    known: Vec<String>,
}

impl Saved {
    /// The owner's own zone, used for "today" even when no quiet window applies.
    pub fn owner_zone(&self) -> String {
        self.locale
            .as_ref()
            .and_then(|v| v.get("timezone"))
            .and_then(Value::as_str)
            .filter(|z| z.len() <= 100 && self.known.iter().any(|k| k.eq_ignore_ascii_case(z)))
            .unwrap_or(DEFAULT_ZONE)
            .to_owned()
    }

    /// The owner's region tag for dates. A missing, blank or over-long one reads as US English.
    pub fn owner_region(&self) -> String {
        self.locale
            .as_ref()
            .and_then(|v| v.get("region"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|r| !r.is_empty() && r.len() <= 35)
            .unwrap_or("en-US")
            .to_owned()
    }

    /// Whether the owner reads a 12-hour clock. Only "12" says so; the default is 24-hour.
    pub fn owner_hour12(&self) -> bool {
        self.locale
            .as_ref()
            .and_then(|v| v.get("dateFormat"))
            .and_then(Value::as_str)
            == Some("12")
    }

    pub fn resolve(&self) -> Resolved {
        resolve(
            self.profile.as_ref(),
            self.alerts.as_ref(),
            self.locale.as_ref(),
            &|zone| self.known.iter().any(|k| k.eq_ignore_ascii_case(zone)),
        )
    }
}

/// Reads the actor's three preference rows.
pub async fn saved(cx: &DataContext, actor: Uuid) -> Result<Saved> {
    let rows = cx
        .db()
        .query(
            "SELECT key, value_json FROM app.preferences WHERE owner_user_id=$1 AND key=ANY($2)",
            &[&actor, &vec![PROFILE_KEY, ALERTS_KEY, LOCALE_KEY]],
        )
        .await?;
    let find = |key: &str| {
        rows.iter()
            .find(|r| r.get::<_, String>(0) == key)
            .map(|r| r.get::<_, Value>(1))
    };
    let (profile, alerts, locale) = (find(PROFILE_KEY), find(ALERTS_KEY), find(LOCALE_KEY));
    let mut zones: Vec<String> = Vec::new();
    for value in [&profile, &locale].into_iter().flatten() {
        if let Some(z) = value.get("timezone").and_then(Value::as_str) {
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
    Ok(Saved {
        profile,
        alerts,
        locale,
        known,
    })
}

/// Reads the actor's three preference rows and returns their quiet window.
pub(crate) async fn window(cx: &DataContext, actor: Uuid) -> Result<Option<Window>> {
    Ok(match saved(cx, actor).await?.resolve() {
        Resolved::Window(w) => Some(w),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn all(_: &str) -> bool {
        true
    }

    #[test]
    fn nothing_saved_means_no_deferral() {
        assert_eq!(classify(None, None, None, &all), None);
    }

    #[test]
    fn profile_window_uses_its_own_zone_else_the_owner_zone() {
        let profile =
            json!({"enabled":true,"start":"22:00","end":"07:00","timezone":"Europe/London"});
        let w = classify(Some(&profile), None, None, &all).unwrap();
        assert_eq!(
            (w.start.as_str(), w.zone.as_str()),
            ("22:00", "Europe/London")
        );
        let profile = json!({"enabled":true,"start":"22:00","end":"07:00"});
        let locale = json!({"timezone":"Asia/Tokyo"});
        assert_eq!(
            classify(Some(&profile), None, Some(&locale), &all)
                .unwrap()
                .zone,
            "Asia/Tokyo"
        );
        assert_eq!(
            classify(Some(&profile), None, None, &all).unwrap().zone,
            DEFAULT_ZONE
        );
    }

    #[test]
    fn disabled_means_no_deferral() {
        let profile = json!({"enabled":false,"start":"22:00","end":"07:00"});
        assert_eq!(classify(Some(&profile), None, None, &all), None);
    }

    #[test]
    fn older_alert_schedule_applies_when_profile_is_absent() {
        let alerts = json!({"version":1,"quietHours":{"enabled":true,"startLocalTime":"21:30","endLocalTime":"06:00"}});
        assert_eq!(
            classify(None, Some(&alerts), None, &all).unwrap().start,
            "21:30"
        );
    }

    #[test]
    fn conflicting_schedules_defer_nothing_until_profile_is_canonical() {
        let profile = json!({"enabled":true,"start":"22:00","end":"07:00"});
        let alerts = json!({"version":1,"quietHours":{"enabled":true,"startLocalTime":"21:30","endLocalTime":"06:00"}});
        assert_eq!(classify(Some(&profile), Some(&alerts), None, &all), None);
        let marked = json!({"enabled":true,"start":"22:00","end":"07:00","authority":"canonical"});
        assert_eq!(
            classify(Some(&marked), Some(&alerts), None, &all)
                .unwrap()
                .end,
            "07:00"
        );
        let frozen = json!({"enabled":true,"start":"22:00","end":"07:00","authority":"unresolved"});
        assert_eq!(classify(Some(&frozen), Some(&alerts), None, &all), None);
    }

    #[test]
    fn malformed_values_defer_nothing() {
        for bad in [
            json!({"enabled":true,"start":"25:00","end":"07:00"}),
            json!({"enabled":"yes","start":"22:00","end":"07:00"}),
            json!({"enabled":true,"start":"22:00","end":"07:00","timezone":"Nowhere/Land"}),
            json!("text"),
        ] {
            let known = |z: &str| z != "Nowhere/Land";
            assert_eq!(classify(Some(&bad), None, None, &known), None, "{bad}");
        }
    }
}

#[cfg(test)]
mod authority_tests {
    use super::*;
    use serde_json::json;

    fn all(_: &str) -> bool {
        true
    }

    #[test]
    fn nothing_saved_is_the_default_schedule_and_off() {
        let a = authority(None, None, None, &all);
        assert_eq!(a.status, Status::Default);
        assert_eq!(a.effective, Some(default_schedule()));
    }

    #[test]
    fn a_partial_alert_schedule_takes_the_defaults_for_what_it_omits() {
        let alerts = json!({"version":1,"quietHours":{"enabled":false}});
        let a = authority(None, Some(&alerts), None, &all);
        assert_eq!(a.status, Status::Carried);
        let s = a.effective.unwrap();
        assert_eq!(
            (s.enabled, s.start.as_str(), s.end.as_str()),
            (false, "22:00", "08:00")
        );
    }

    #[test]
    fn an_alert_record_that_does_not_parse_is_malformed() {
        for alerts in [
            json!({"quietHours":{"enabled":true}}),
            json!({"version":1,"dailyCardCap":99,"quietHours":{}}),
        ] {
            assert_eq!(
                authority(None, Some(&alerts), None, &all).status,
                Status::Malformed,
                "{alerts}"
            );
        }
    }

    #[test]
    fn a_record_without_a_quiet_schedule_leaves_profile_alone() {
        let alerts = json!({"version":1,"automaticEmailAlerts":true});
        assert_eq!(
            authority(None, Some(&alerts), None, &all).status,
            Status::Default
        );
    }
}
