//! You / Assistant and You / Alerts: the person's assistant name, answer length, own
//! instructions and push level.
//!
//! Every value is a preference row owned by the actor. Writes go through the owner-scoped data
//! context, so row security confines them to the actor's own rows.

use axum::body::Bytes;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use axum::{Extension, Router};
use safety_core::access::AccessContext;
use safety_core::db::{DataContext, Database};
use safety_core::error::{json_reply, ApiError};
use serde_json::{json, Map, Value};

use crate::chat_instructions::{
    clean_assistant_name, saved_assistant_name, saved_own_instructions, AnswerStyle,
    ASSISTANT_NAME_MAX, CHAT_SETTINGS_KEY, DEFAULT_ASSISTANT_NAME, OWN_INSTRUCTIONS_MAX,
    PERSONA_KEY,
};

pub const SENSITIVITY_KEY: &str = "notifications:sensitivity";
pub const SENSITIVITIES: &[&str] = &["quiet", "balanced", "proactive"];

pub fn routes(database: Database) -> Router {
    Router::new()
        .route("/api/me/assistant", get(read_assistant).put(save_assistant))
        .route("/api/me/assistant/instructions", put(save_instructions))
        .route(
            "/api/me/notification-sensitivity",
            get(read_sensitivity).put(save_sensitivity),
        )
        .with_state(database)
}

type Shared = State<Database>;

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

/// Writes the actor's own row. The owner comes from the session, never from the request.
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

/// Sets one field of an object preference, keeping the fields other screens own.
fn merged(saved: Option<Value>, field: &str, value: Value) -> Value {
    let mut map = match saved {
        Some(Value::Object(map)) => map,
        _ => Map::new(),
    };
    map.insert(field.to_owned(), value);
    Value::Object(map)
}

fn assistant_reply(persona: Option<&Value>, chat: Option<&Value>) -> Value {
    let style = chat
        .and_then(|c| c.get("responseStyle"))
        .and_then(Value::as_str);
    json!({
        "name": saved_assistant_name(persona).unwrap_or_else(|| DEFAULT_ASSISTANT_NAME.to_owned()),
        "answers": AnswerStyle::from_saved(style).saved_id(),
        "instructions": saved_own_instructions(persona).unwrap_or_default(),
    })
}

async fn current(cx: &DataContext) -> Result<Value, ApiError> {
    let persona = preference(cx, PERSONA_KEY).await?;
    let chat = preference(cx, CHAT_SETTINGS_KEY).await?;
    Ok(assistant_reply(persona.as_ref(), chat.as_ref()))
}

async fn read_assistant(
    State(db): Shared,
    Extension(access): Extension<AccessContext>,
) -> Response {
    answer(
        async {
            let cx = DataContext::open(&db, &access).await?;
            let reply = current(&cx).await?;
            cx.commit().await?;
            Ok(reply)
        }
        .await,
    )
}

/// The cleaned assistant name, or why it is refused.
pub fn clean_name(raw: Option<&Value>) -> Result<String, ApiError> {
    let raw = raw
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::http(400, "Give your assistant a name"))?;
    if raw.trim().chars().count() > ASSISTANT_NAME_MAX {
        return Err(ApiError::http(
            400,
            "Name is too long. Use 80 characters or fewer.",
        ));
    }
    let name = clean_assistant_name(raw);
    if name.is_empty() {
        return Err(ApiError::http(400, "Give your assistant a name"));
    }
    Ok(name)
}

/// The saved id for an answer length, or why it is refused.
pub fn clean_answers(raw: Option<&Value>) -> Result<&'static str, ApiError> {
    match raw.and_then(Value::as_str) {
        Some(id @ ("concise" | "balanced" | "detailed")) => {
            Ok(AnswerStyle::from_saved(Some(id)).saved_id())
        }
        _ => Err(ApiError::http(400, "Choose brief, balanced or detailed")),
    }
}

/// Name and answer length. The person's own instructions have their own route, which chat
/// cannot call.
async fn save_assistant(
    State(db): Shared,
    Extension(access): Extension<AccessContext>,
    body: Bytes,
) -> Response {
    answer(
        async {
            let body = body_json(&body)?;
            if body.is_empty() || body.keys().any(|k| k != "name" && k != "answers") {
                return Err(ApiError::http(
                    400,
                    "Only the name and answer length change here",
                ));
            }
            let name = body.get("name").map(|v| clean_name(Some(v))).transpose()?;
            let answers = body
                .get("answers")
                .map(|v| clean_answers(Some(v)))
                .transpose()?;
            let cx = DataContext::open(&db, &access).await?;
            if let Some(name) = name {
                let next = merged(
                    preference(&cx, PERSONA_KEY).await?,
                    "assistantName",
                    json!(name),
                );
                put_preference(&cx, PERSONA_KEY, &next).await?;
            }
            if let Some(answers) = answers {
                let next = merged(
                    preference(&cx, CHAT_SETTINGS_KEY).await?,
                    "responseStyle",
                    json!(answers),
                );
                put_preference(&cx, CHAT_SETTINGS_KEY, &next).await?;
            }
            let reply = current(&cx).await?;
            cx.commit().await?;
            Ok(reply)
        }
        .await,
    )
}

/// The person's own instructions, trimmed and bounded. Empty clears them.
pub fn clean_instructions(raw: Option<&Value>) -> Result<String, ApiError> {
    let text = raw
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::http(400, "Instructions must be text"))?
        .trim();
    if text.chars().count() > OWN_INSTRUCTIONS_MAX {
        return Err(ApiError::http(
            400,
            "Instructions are too long. Use 4,000 characters or fewer.",
        ));
    }
    Ok(text.to_owned())
}

async fn save_instructions(
    State(db): Shared,
    Extension(access): Extension<AccessContext>,
    body: Bytes,
) -> Response {
    answer(
        async {
            let body = body_json(&body)?;
            if body.keys().any(|k| k != "instructions") {
                return Err(ApiError::http(400, "Only your instructions change here"));
            }
            let text = clean_instructions(body.get("instructions"))?;
            let cx = DataContext::open(&db, &access).await?;
            let next = merged(
                preference(&cx, PERSONA_KEY).await?,
                "personaText",
                json!(text),
            );
            put_preference(&cx, PERSONA_KEY, &next).await?;
            let reply = current(&cx).await?;
            cx.commit().await?;
            Ok(reply)
        }
        .await,
    )
}

// ----- Push level -----

fn effective_sensitivity(saved: Option<&Value>) -> &'static str {
    let saved = saved
        .and_then(|v| v.get("sensitivity"))
        .and_then(Value::as_str);
    SENSITIVITIES
        .iter()
        .find(|s| Some(**s) == saved)
        .copied()
        .unwrap_or("balanced")
}

async fn read_sensitivity(
    State(db): Shared,
    Extension(access): Extension<AccessContext>,
) -> Response {
    answer(
        async {
            let cx = DataContext::open(&db, &access).await?;
            let level = effective_sensitivity(preference(&cx, SENSITIVITY_KEY).await?.as_ref());
            cx.commit().await?;
            Ok(json!({ "sensitivity": level }))
        }
        .await,
    )
}

async fn save_sensitivity(
    State(db): Shared,
    Extension(access): Extension<AccessContext>,
    body: Bytes,
) -> Response {
    answer(
        async {
            let body = body_json(&body)?;
            let level = body.get("sensitivity").and_then(Value::as_str);
            let Some(level) = SENSITIVITIES.iter().find(|s| Some(**s) == level) else {
                return Err(ApiError::http(400, "Choose quiet, balanced or proactive"));
            };
            let cx = DataContext::open(&db, &access).await?;
            put_preference(&cx, SENSITIVITY_KEY, &json!({ "sensitivity": level })).await?;
            cx.commit().await?;
            Ok(json!({ "sensitivity": level }))
        }
        .await,
    )
}

#[cfg(test)]
#[path = "assistant_settings_gate_tests.rs"]
mod gate_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_cleaned_and_bounded() {
        assert_eq!(clean_name(Some(&json!("  Juni*per "))).unwrap(), "Juniper");
        assert!(clean_name(Some(&json!("<>#"))).is_err());
        assert!(clean_name(None).is_err());
        assert!(clean_name(Some(&json!("x".repeat(80)))).is_ok());
        let long = clean_name(Some(&json!("x".repeat(81)))).unwrap_err();
        assert!(format!("{long:?}").contains("80 characters or fewer"));
    }

    #[test]
    fn answers_and_levels_take_only_listed_values() {
        assert_eq!(clean_answers(Some(&json!("concise"))).unwrap(), "concise");
        assert!(clean_answers(Some(&json!("short"))).is_err());
        assert_eq!(effective_sensitivity(None), "balanced");
        assert_eq!(
            effective_sensitivity(Some(&json!({ "sensitivity": "quiet" }))),
            "quiet"
        );
        assert_eq!(
            effective_sensitivity(Some(&json!({ "sensitivity": "loud" }))),
            "balanced"
        );
    }

    #[test]
    fn instructions_are_trimmed_bounded_and_clearable() {
        assert_eq!(
            clean_instructions(Some(&json!("  Be kind.\n"))).unwrap(),
            "Be kind."
        );
        assert_eq!(clean_instructions(Some(&json!(""))).unwrap(), "");
        assert!(clean_instructions(Some(&json!("x".repeat(4001)))).is_err());
        assert!(clean_instructions(None).is_err());
    }

    #[test]
    fn saves_keep_fields_other_screens_own() {
        let chat = json!({ "responseStyle": "balanced", "frontDoorDisabled": true });
        let next = merged(Some(chat), "responseStyle", json!("detailed"));
        assert_eq!(
            next,
            json!({ "responseStyle": "detailed", "frontDoorDisabled": true })
        );
        let reply = assistant_reply(None, None);
        assert_eq!(
            reply,
            json!({ "name": "Moss", "answers": "balanced", "instructions": "" })
        );
    }
}
