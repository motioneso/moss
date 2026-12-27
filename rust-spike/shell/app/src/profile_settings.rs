//! You / Profile and You / Appearance: the person's own name, locale, theme and sign-ins.
//!
//! Every write is the actor's own. Names update only the actor's row, preferences go through the
//! owner-scoped data context, and sign-ins go through the auth boundary scoped to the actor.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get};
use axum::{Extension, Router};
use chrono::{DateTime, SecondsFormat, Utc};
use moss_module_host::quiet_hours_write::freeze_before_locale_write;
use safety_core::access::AccessContext;
use safety_core::auth::{self, Revoked};
use safety_core::db::DataContext;
use safety_core::error::{json_reply, ApiError};
use safety_core::http::Platform;
use serde_json::{json, Map, Value};
use uuid::Uuid;

pub const NAME_MAX: usize = 60;
pub(crate) const LOCALE_KEY: &str = "locale";
const THEME_KEY: &str = "themes.active";
const MODE_KEY: &str = "themes.color-mode";
const TASK_COLORS_KEY: &str = "themes.task-colors";
const TASK_COLOR_SLOTS: &[&str] = &["working", "needsYou", "ready", "waiting"];
const DEFAULT_ZONE: &str = "America/Los_Angeles";
const DEFAULT_REGION: &str = "en-US";
pub const REGIONS: &[(&str, &str)] = &[
    ("en-US", "English (United States)"),
    ("en-GB", "English (United Kingdom)"),
    ("fr-FR", "Français (France)"),
    ("de-DE", "Deutsch (Deutschland)"),
];
pub const THEMES: &[(&str, &str)] = &[
    ("light", "Forest"),
    ("sage", "Sage"),
    ("canyon", "Canyon"),
    ("teal", "Teal"),
    ("dusk", "Dusk"),
];
const MODES: &[&str] = &["light", "dark", "system"];

pub fn routes(platform: Arc<Platform>) -> Router {
    Router::new()
        .route("/api/me/profile", get(read_profile).patch(save_name))
        .route("/api/me/locale", get(read_locale).put(save_locale))
        .route(
            "/api/me/appearance",
            get(read_appearance).put(save_appearance),
        )
        .route("/api/me/sessions", get(list_sessions))
        .route("/api/me/sessions/others", delete(end_other_sessions))
        .route("/api/me/sessions/{id}", delete(end_session))
        .with_state(platform)
}

type Shared = State<Arc<Platform>>;

fn answer(outcome: Result<Value, ApiError>) -> Response {
    match outcome {
        Ok(body) => json_reply(200, &body),
        Err(error) => error.into_response(),
    }
}

fn body_json(body: &Bytes) -> Result<Map<String, Value>, ApiError> {
    match serde_json::from_slice::<Value>(body) {
        Ok(Value::Object(map)) => Ok(map),
        _ => Err(ApiError::framework(400, "Body must be a JSON object")),
    }
}

// ----- Name -----

/// The trimmed display name, or why it is refused.
pub fn clean_name(raw: Option<&Value>) -> Result<String, ApiError> {
    let name = raw
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default();
    if name.is_empty() {
        return Err(ApiError::http(400, "Display name is required"));
    }
    if name.chars().count() > NAME_MAX {
        return Err(ApiError::http(
            400,
            "Name is too long. Use 60 characters or fewer.",
        ));
    }
    Ok(name.to_owned())
}

async fn own_name(cx: &DataContext) -> Result<String, ApiError> {
    let row = cx
        .db()
        .query_opt(
            "SELECT name FROM app.users WHERE id = app.current_actor_user_id()",
            &[],
        )
        .await?;
    Ok(row
        .and_then(|r| r.get::<_, Option<String>>(0))
        .unwrap_or_default())
}

async fn read_profile(State(p): Shared, Extension(access): Extension<AccessContext>) -> Response {
    answer(
        async {
            let cx = DataContext::open(&p.app, &access).await?;
            let name = own_name(&cx).await?;
            cx.commit().await?;
            Ok(json!({ "name": name }))
        }
        .await,
    )
}

/// Renames the actor. The row is pinned to the actor here, because an admin's update policy
/// would otherwise let the statement reach another person's row.
pub async fn rename_self(cx: &DataContext, name: &str) -> Result<u64, ApiError> {
    Ok(cx
        .db()
        .execute(
            "UPDATE app.users SET name = $1, updated_at = now() WHERE id = app.current_actor_user_id()",
            &[&name],
        )
        .await?)
}

async fn save_name(
    State(p): Shared,
    Extension(access): Extension<AccessContext>,
    body: Bytes,
) -> Response {
    answer(
        async {
            let body = body_json(&body)?;
            // Only the actor's own name is writable here; a target id is refused, not ignored.
            if body.keys().any(|k| k != "name") {
                return Err(ApiError::http(
                    400,
                    "Only the display name can be changed here",
                ));
            }
            let name = clean_name(body.get("name"))?;
            let cx = DataContext::open(&p.app, &access).await?;
            if rename_self(&cx, &name).await? != 1 {
                return Err(ApiError::Internal("profile: own row not updated".into()));
            }
            cx.commit().await?;
            Ok(json!({ "name": name }))
        }
        .await,
    )
}

// ----- Locale -----

async fn preference(cx: &DataContext, key: &str) -> Result<Option<Value>, ApiError> {
    Ok(cx
        .db()
        .query_opt(
            "SELECT value_json FROM app.preferences WHERE owner_user_id = $1 AND key = $2",
            &[&cx.actor_user_id(), &key],
        )
        .await?
        .map(|r| r.get(0)))
}

async fn put_preference(cx: &DataContext, key: &str, value: &Value) -> Result<(), ApiError> {
    cx.db()
        .execute(
            "INSERT INTO app.preferences(owner_user_id, key, value_json, updated_at)
             VALUES (app.current_actor_user_id(), $1, $2, now())
             ON CONFLICT (owner_user_id, key)
             DO UPDATE SET value_json = EXCLUDED.value_json,
                           revision = app.preferences.revision + 1, updated_at = now()",
            &[&key, value],
        )
        .await?;
    Ok(())
}

/// The saved locale over its defaults, as the old route answered it.
fn effective_locale(saved: Option<&Value>) -> Value {
    let text = |k: &str| {
        saved
            .and_then(|v| v.get(k))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|t| !t.is_empty())
    };
    json!({
        "timezone": text("timezone").unwrap_or(DEFAULT_ZONE),
        "region": text("region").unwrap_or(DEFAULT_REGION),
        "dateFormat": if text("dateFormat") == Some("12") { "12" } else { "24" },
    })
}

/// True when the person chose the 12 hour clock.
pub(crate) fn twelve_hour_clock(saved: Option<&Value>) -> bool {
    effective_locale(saved)["dateFormat"] == "12"
}

/// Named zones from the database, labelled with today's offset and sorted by it.
async fn zones(cx: &DataContext) -> Result<Vec<Value>, ApiError> {
    let rows = cx
        .db()
        .query(
            "SELECT name, extract(epoch FROM utc_offset)::int FROM pg_timezone_names
              WHERE name ~ '^(Africa|America|Antarctica|Arctic|Asia|Atlantic|Australia|Europe|Indian|Pacific)/'
                 OR name = 'UTC'
              ORDER BY utc_offset, name",
            &[],
        )
        .await?;
    Ok(rows
        .iter()
        .map(|r| {
            let (name, seconds): (String, i32) = (r.get(0), r.get(1));
            let sign = if seconds < 0 { '-' } else { '+' };
            let minutes = seconds.unsigned_abs() / 60;
            let offset = format!("{sign}{:02}:{:02}", minutes / 60, minutes % 60);
            json!({ "id": name, "label": format!("(UTC{offset}) {}", name.replace('_', " ")) })
        })
        .collect())
}

async fn zone_known(cx: &DataContext, zone: &str) -> Result<bool, ApiError> {
    Ok(cx
        .db()
        .query_opt(
            "SELECT 1 FROM pg_timezone_names
              WHERE name = $1 AND name NOT LIKE 'posix/%' AND name NOT LIKE 'right/%'",
            &[&zone],
        )
        .await?
        .is_some())
}

fn locale_reply(locale: Value, zones: Vec<Value>) -> Value {
    let regions: Vec<Value> = REGIONS
        .iter()
        .map(|(id, label)| json!({ "id": id, "label": label }))
        .collect();
    json!({ "locale": locale, "zones": zones, "regions": regions })
}

async fn read_locale(State(p): Shared, Extension(access): Extension<AccessContext>) -> Response {
    answer(
        async {
            let cx = DataContext::open(&p.app, &access).await?;
            let locale = effective_locale(preference(&cx, LOCALE_KEY).await?.as_ref());
            let zones = zones(&cx).await?;
            cx.commit().await?;
            Ok(locale_reply(locale, zones))
        }
        .await,
    )
}

/// Applies a one-field patch to the effective locale, refusing values outside the choices.
pub fn patch_locale(current: &Value, patch: &Map<String, Value>) -> Result<Value, ApiError> {
    let mut next = current.as_object().cloned().unwrap_or_default();
    if patch.is_empty() {
        return Err(ApiError::http(400, "Nothing to save"));
    }
    for (key, value) in patch {
        let text = value.as_str().map(str::trim).unwrap_or_default();
        let ok = match key.as_str() {
            "timezone" => !text.is_empty() && text.len() <= 64,
            "region" => REGIONS.iter().any(|(id, _)| *id == text),
            "dateFormat" => text == "12" || text == "24",
            _ => return Err(ApiError::http(400, format!("Unknown locale field {key}"))),
        };
        if !ok {
            return Err(ApiError::http(400, "Choose one of the listed options"));
        }
        next.insert(key.clone(), json!(text));
    }
    Ok(Value::Object(next))
}

async fn save_locale(
    State(p): Shared,
    Extension(access): Extension<AccessContext>,
    body: Bytes,
) -> Response {
    answer(
        async {
            let patch = body_json(&body)?;
            let cx = DataContext::open(&p.app, &access).await?;
            freeze_before_locale_write(&cx).await?;
            let current = effective_locale(preference(&cx, LOCALE_KEY).await?.as_ref());
            let next = patch_locale(&current, &patch)?;
            let zone = next["timezone"].as_str().unwrap_or_default();
            if patch.contains_key("timezone") && !zone_known(&cx, zone).await? {
                return Err(ApiError::http(400, "Choose a time zone from the list"));
            }
            put_preference(&cx, LOCALE_KEY, &next).await?;
            cx.commit().await?;
            Ok(json!({ "locale": next }))
        }
        .await,
    )
}

// ----- Appearance -----

/// The saved theme and mode as the shell applies them. A legacy "dark" theme id means the
/// Forest palette in dark mode; nothing saved follows the device.
pub fn effective_appearance(theme: Option<&Value>, mode: Option<&Value>) -> Value {
    let theme = theme.and_then(Value::as_str);
    let mode = match (theme, mode.and_then(Value::as_str)) {
        (_, Some(m)) if MODES.contains(&m) => m,
        (Some("dark"), _) => "dark",
        _ => "system",
    };
    let theme = theme
        .filter(|t| THEMES.iter().any(|(id, _)| id == t))
        .unwrap_or("light");
    json!({ "theme": theme, "mode": mode })
}

fn valid_hex_color(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.len() == 7
        && trimmed.starts_with('#')
        && trimmed[1..].bytes().all(|b| b.is_ascii_hexdigit())
    {
        Some(trimmed.to_ascii_lowercase())
    } else {
        None
    }
}

/// Normalises saved task status dot colour overrides; unset slots stay `null` so theme tokens apply.
pub fn effective_task_colors(saved: Option<&Value>) -> Value {
    let mut out = Map::new();
    for slot in TASK_COLOR_SLOTS {
        let value = saved
            .and_then(|v| v.get(*slot))
            .and_then(Value::as_str)
            .and_then(valid_hex_color)
            .map(Value::String)
            .unwrap_or(Value::Null);
        out.insert((*slot).to_string(), value);
    }
    Value::Object(out)
}

/// Applies a partial patch to the saved task dot colours. Each key accepts a `#rrggbb` hex colour
/// or `null` to reset that slot to the theme default.
pub fn patch_task_colors(current: &Value, patch: &Map<String, Value>) -> Result<Value, ApiError> {
    let mut next = effective_task_colors(Some(current))
        .as_object()
        .cloned()
        .unwrap_or_default();
    if patch.is_empty() {
        return Err(ApiError::http(400, "Nothing to save"));
    }
    for (key, value) in patch {
        if !TASK_COLOR_SLOTS.contains(&key.as_str()) {
            return Err(ApiError::http(
                400,
                format!("Unknown task colour slot {key}"),
            ));
        }
        match value {
            Value::Null => {
                next.insert(key.clone(), Value::Null);
            }
            Value::String(s) => {
                let hex = valid_hex_color(s).ok_or_else(|| {
                    ApiError::http(400, "Task colours must be 6-digit hex codes like #2f8f4e")
                })?;
                next.insert(key.clone(), Value::String(hex));
            }
            _ => {
                return Err(ApiError::http(
                    400,
                    "Task colours must be 6-digit hex codes or null",
                ));
            }
        }
    }
    Ok(Value::Object(next))
}

fn appearance_reply(mut current: Value, task_colors: Value) -> Value {
    if let Some(obj) = current.as_object_mut() {
        obj.insert("taskColors".into(), task_colors);
    }
    let themes: Vec<Value> = THEMES
        .iter()
        .map(|(id, name)| json!({ "id": id, "name": name }))
        .collect();
    json!({ "appearance": current, "themes": themes })
}

async fn read_appearance(
    State(p): Shared,
    Extension(access): Extension<AccessContext>,
) -> Response {
    answer(
        async {
            let cx = DataContext::open(&p.app, &access).await?;
            let current = effective_appearance(
                preference(&cx, THEME_KEY).await?.as_ref(),
                preference(&cx, MODE_KEY).await?.as_ref(),
            );
            let task_colors =
                effective_task_colors(preference(&cx, TASK_COLORS_KEY).await?.as_ref());
            cx.commit().await?;
            Ok(appearance_reply(current, task_colors))
        }
        .await,
    )
}

async fn save_appearance(
    State(p): Shared,
    Extension(access): Extension<AccessContext>,
    body: Bytes,
) -> Response {
    answer(
        async {
            let patch = body_json(&body)?;
            let theme = patch.get("theme").map(|v| v.as_str().unwrap_or_default());
            let mode = patch.get("mode").map(|v| v.as_str().unwrap_or_default());
            let task_colors_patch = patch.get("taskColors");
            let reset_task_colors = patch
                .get("resetTaskColors")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if theme.is_none()
                && mode.is_none()
                && task_colors_patch.is_none()
                && !reset_task_colors
            {
                return Err(ApiError::http(400, "Nothing to save"));
            }
            if theme.is_some_and(|t| !THEMES.iter().any(|(id, _)| *id == t)) {
                return Err(ApiError::http(400, "Choose one of the listed themes"));
            }
            if mode.is_some_and(|m| !MODES.contains(&m)) {
                return Err(ApiError::http(400, "Choose light, dark or match device"));
            }
            let cx = DataContext::open(&p.app, &access).await?;

            // A legacy "dark" theme carries its mode, so a theme-only save keeps that mode.
            let saved_mode = preference(&cx, MODE_KEY).await?;
            let mode = match (theme, mode, saved_mode.is_none()) {
                (Some(_), None, true) => {
                    let before =
                        effective_appearance(preference(&cx, THEME_KEY).await?.as_ref(), None);
                    before["mode"].as_str().map(str::to_owned)
                }
                _ => mode.map(str::to_owned),
            };
            if let Some(theme) = theme {
                put_preference(&cx, THEME_KEY, &json!(theme)).await?;
            }
            if let Some(mode) = mode {
                put_preference(&cx, MODE_KEY, &json!(mode)).await?;
            }
            if reset_task_colors {
                let empty = effective_task_colors(None);
                put_preference(&cx, TASK_COLORS_KEY, &empty).await?;
            } else if let Some(raw_colors) = task_colors_patch {
                let obj = raw_colors
                    .as_object()
                    .ok_or_else(|| ApiError::http(400, "taskColors must be an object"))?;
                let existing =
                    effective_task_colors(preference(&cx, TASK_COLORS_KEY).await?.as_ref());
                let next_colors = patch_task_colors(&existing, obj)?;
                put_preference(&cx, TASK_COLORS_KEY, &next_colors).await?;
            }
            let current = effective_appearance(
                preference(&cx, THEME_KEY).await?.as_ref(),
                preference(&cx, MODE_KEY).await?.as_ref(),
            );
            let task_colors =
                effective_task_colors(preference(&cx, TASK_COLORS_KEY).await?.as_ref());
            cx.commit().await?;
            Ok(appearance_reply(current, task_colors))
        }
        .await,
    )
}

// ----- Sign-ins -----

/// A short device name from a user agent, such as "Firefox on Linux".
pub fn device_label(agent: Option<&str>) -> String {
    let Some(agent) = agent.filter(|a| !a.trim().is_empty()) else {
        return "Unknown device".into();
    };
    if agent.contains("Tauri") || agent.contains("Moss") {
        return "Desktop app".into();
    }
    let browser = [
        ("Edg/", "Edge"),
        ("Firefox/", "Firefox"),
        ("Chrome/", "Chrome"),
        ("Safari/", "Safari"),
    ]
    .iter()
    .find(|(mark, _)| agent.contains(mark))
    .map(|(_, name)| *name);
    let system = [
        ("Android", "Android"),
        ("iPhone", "iPhone"),
        ("iPad", "iPad"),
        ("Windows", "Windows"),
        ("Mac OS X", "macOS"),
        ("Linux", "Linux"),
    ]
    .iter()
    .find(|(mark, _)| agent.contains(mark))
    .map(|(_, name)| *name);
    match (browser, system) {
        (Some(b), Some(s)) => format!("{b} on {s}"),
        (Some(b), None) => b.into(),
        (None, Some(s)) => s.into(),
        (None, None) => "Unknown device".into(),
    }
}

fn stamp(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Millis, true)
}

async fn list_sessions(
    State(p): Shared,
    Extension(access): Extension<AccessContext>,
    headers: HeaderMap,
) -> Response {
    answer(
        async {
            let mut sessions = auth::own_sessions(&p, &headers, access.actor_user_id()).await?;

            // This device first, then most recently active.
            sessions.sort_by_key(|s| !s.current);
            let sessions: Vec<Value> = sessions
                .iter()
                .map(|s| {
                    json!({
                        "id": s.id,
                        "isCurrent": s.current,
                        "createdAt": stamp(s.created_at),
                        "lastSeenAt": stamp(s.last_seen),
                        "device": device_label(s.user_agent.as_deref()),
                    })
                })
                .collect();
            Ok(json!({ "sessions": sessions }))
        }
        .await,
    )
}

async fn end_session(
    State(p): Shared,
    Extension(access): Extension<AccessContext>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    answer(
        async {
            let id = Uuid::parse_str(&id).map_err(|_| ApiError::http(404, "Session not found"))?;
            match auth::revoke_own_session(&p, &headers, access.actor_user_id(), id).await? {
                Revoked::Ended => Ok(json!({ "success": true })),
                Revoked::Current => Err(ApiError::http(422, "Use sign out to end this session")),
                // Unknown and someone else's ids answer alike, so ids cannot be probed.
                Revoked::Missing => Err(ApiError::http(404, "Session not found")),
            }
        }
        .await,
    )
}

async fn end_other_sessions(
    State(p): Shared,
    Extension(access): Extension<AccessContext>,
    headers: HeaderMap,
) -> Response {
    answer(
        async {
            let count = auth::revoke_other_sessions(&p, &headers, access.actor_user_id()).await?;
            Ok(json!({ "success": true, "count": count }))
        }
        .await,
    )
}

#[cfg(test)]
#[path = "profile_settings_gate_tests.rs"]
mod gate_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_trimmed_and_bounded() {
        assert_eq!(clean_name(Some(&json!("  Ada  "))).unwrap(), "Ada");
        assert!(clean_name(Some(&json!("   "))).is_err());
        assert!(clean_name(None).is_err());
        assert!(clean_name(Some(&json!("x".repeat(60)))).is_ok());
        let long = clean_name(Some(&json!("x".repeat(61)))).unwrap_err();
        assert!(format!("{long:?}").contains("60 characters or fewer"));
    }

    #[test]
    fn locale_patch_keeps_other_fields_and_refuses_unknown_values() {
        let current = effective_locale(None);
        let patch = json!({ "dateFormat": "12" });
        let next = patch_locale(&current, patch.as_object().unwrap()).unwrap();
        assert_eq!(next["dateFormat"], "12");
        assert_eq!(next["timezone"], DEFAULT_ZONE);
        for bad in [
            json!({ "region": "xx-XX" }),
            json!({ "dateFormat": "13" }),
            json!({ "timezone": "" }),
            json!({ "owner": "someone" }),
            json!({}),
        ] {
            assert!(patch_locale(&current, bad.as_object().unwrap()).is_err());
        }
    }

    #[test]
    fn appearance_reads_legacy_and_missing_values() {
        let none = effective_appearance(None, None);
        assert_eq!(none, json!({ "theme": "light", "mode": "system" }));
        let legacy = effective_appearance(Some(&json!("dark")), None);
        assert_eq!(legacy, json!({ "theme": "light", "mode": "dark" }));
        let saved = effective_appearance(Some(&json!("dusk")), Some(&json!("light")));
        assert_eq!(saved, json!({ "theme": "dusk", "mode": "light" }));
    }

    #[test]
    fn task_colors_validate_merge_and_reset() {
        let empty = effective_task_colors(None);
        assert_eq!(
            empty,
            json!({ "working": null, "needsYou": null, "ready": null, "waiting": null })
        );
        let merged = patch_task_colors(
            &empty,
            json!({ "ready": "#2F8F4E", "working": "#d4961a" })
                .as_object()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(merged["ready"], "#2f8f4e");
        assert_eq!(merged["working"], "#d4961a");
        assert!(merged["needsYou"].is_null());

        let cleared =
            patch_task_colors(&merged, json!({ "working": null }).as_object().unwrap()).unwrap();
        assert_eq!(cleared["ready"], "#2f8f4e");
        assert!(cleared["working"].is_null());

        for bad in [
            json!({ "ready": "green" }),
            json!({ "ready": "#fff" }),
            json!({ "ready": "#zzzzzz" }),
            json!({ "unknown": "#112233" }),
            json!({}),
        ] {
            assert!(patch_task_colors(&empty, bad.as_object().unwrap()).is_err());
        }
    }

    #[test]
    fn device_labels_read_common_agents() {
        let firefox = "Mozilla/5.0 (X11; Linux x86_64; rv:128.0) Gecko/20100101 Firefox/128.0";
        assert_eq!(device_label(Some(firefox)), "Firefox on Linux");
        assert_eq!(device_label(None), "Unknown device");
    }
}
