//! The notification digest's way into email: Connectors' host-only digest job address.
//! Connectors picks the sending account and holds the credentials.

use async_trait::async_trait;
use axum::{body::Bytes, extract::State, response::Response, Extension};
use moss_host_jobs::digest_job::{self, DigestPort, Sent};
use moss_host_jobs::digest_settings::{self, Unavailable};
use safety_core::access::AccessContext;
use safety_core::error::{json_reply, ApiError};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::modules::Slot;
use moss_platform_jobs::Queue;
use safety_core::db::{DataContext, Database};

pub struct ConnectorsDigest {
    pub modules: Slot,
}

#[async_trait]
impl DigestPort for ConnectorsDigest {
    async fn send(&self, actor: Uuid, to: &str, subject: &str, text: &str) -> Sent {
        let Some(application) = self
            .modules
            .lock()
            .ok()
            .and_then(|slot| slot.as_ref().map(|m| m.application.clone()))
        else {
            return Sent::Failed;
        };
        let access = AccessContext::new(actor, Uuid::new_v4());
        let request =
            json!({"queue": "connectors.digest-mail", "to": to, "subject": subject, "body": text})
                .to_string();
        let reply = tokio::task::spawn_blocking(move || {
            application
                .installer
                .call("connectors", access, "job", &request)
        })
        .await;
        let Ok(Ok(reply)) = reply else {
            return Sent::Failed;
        };
        match serde_json::from_str::<Value>(&reply) {
            Ok(v) if v["sent"] == true => Sent::Sent,
            Ok(v) if v["reason"] == "no-sender" => Sent::NoSender,
            _ => Sent::Failed,
        }
    }
}

/// Keeps the person's digest schedule in step with their saved digest setting.
pub async fn reconcile(app: &Database, queue: &Queue, actor: Uuid) {
    let Ok(cx) = DataContext::open(app, &AccessContext::new(actor, Uuid::new_v4())).await else {
        eprintln!("moss-server: digest schedule not saved: database unavailable");
        return;
    };
    let preference = moss_host_jobs::digest_job::read_preference(&cx, actor).await;
    let _ = cx.commit().await;
    match preference {
        Ok(p) => {
            if let Err(error) =
                moss_host_jobs::digest_job::reconcile_schedule(queue, actor, &p).await
            {
                eprintln!("moss-server: digest schedule not saved: {error:?}");
            }
        }
        Err(error) => eprintln!("moss-server: digest schedule not saved: {error:?}"),
    }
}

/// What the digest routes need: the database, the host, and where schedules are saved.
pub struct Routes {
    pub database: Database,
    pub modules: Slot,
    pub queue: &'static std::sync::OnceLock<std::sync::Arc<Queue>>,
}

pub fn routes(state: std::sync::Arc<Routes>) -> axum::Router {
    axum::Router::new()
        .route(
            "/api/me/notification-digest-preference",
            axum::routing::get(read).put(save),
        )
        .with_state(state)
}

/// Why the digest cannot be on, or none. Mail comes first, as in the old route.
async fn unavailable(
    state: &Routes,
    cx: &DataContext,
    access: &AccessContext,
) -> Result<Option<Unavailable>, ApiError> {
    let application = state
        .modules
        .lock()
        .ok()
        .and_then(|slot| slot.as_ref().map(|m| m.application.clone()));
    let Some(application) = application else {
        return Ok(Some(Unavailable::NoEmailConnector));
    };
    let ask = json!({"queue": "connectors.digest-sender"}).to_string();
    let (asker, who) = (application.clone(), access.clone());
    let reply =
        tokio::task::spawn_blocking(move || asker.installer.call("connectors", who, "job", &ask))
            .await;
    let can_send = matches!(reply, Ok(Ok(ref text)) if serde_json::from_str::<Value>(text).is_ok_and(|v| v["available"] == true));
    if !can_send {
        return Ok(Some(Unavailable::NoEmailConnector));
    }
    // Chat posts its own notifications; any other module that can notify counts when not blocked.
    // The install list is read with a blocking call, so it runs off the async threads.
    let (lister, who) = (application.clone(), access.clone());
    let listed = tokio::task::spawn_blocking(move || {
        lister
            .installer
            .installed_for(&who)
            .map(|installed| {
                installed
                    .iter()
                    .filter(|m| !m.is_blocked() && m.manifest.capability("notify").is_ok())
                    .map(|m| m.manifest.id.clone())
                    .collect::<Vec<String>>()
            })
            .unwrap_or_default()
    })
    .await
    .unwrap_or_default();
    let mut modules = vec!["chat".to_owned()];
    modules.extend(listed);
    for module in modules {
        if digest_settings::module_on(cx, access.actor_user_id(), &module)
            .await
            .map_err(internal)?
        {
            return Ok(None);
        }
    }
    Ok(Some(Unavailable::NoEnabledModules))
}

fn internal(error: impl std::fmt::Debug) -> ApiError {
    ApiError::Internal(format!("digest: {error:?}"))
}

async fn read(
    State(state): State<std::sync::Arc<Routes>>,
    Extension(access): Extension<AccessContext>,
) -> Response {
    let outcome = async {
        let cx = DataContext::open(&state.database, &access).await?;
        let preference = digest_job::read_preference(&cx, access.actor_user_id())
            .await
            .map_err(internal)?;
        let why = unavailable(&state, &cx, &access).await?;
        cx.commit().await?;
        Ok::<_, ApiError>(json!({"digest": digest_settings::dto(&preference, why)}))
    }
    .await;
    answer(outcome)
}

async fn save(
    State(state): State<std::sync::Arc<Routes>>,
    Extension(access): Extension<AccessContext>,
    body: Bytes,
) -> Response {
    let outcome = async {
        let value: Value = serde_json::from_slice(&body).map_err(|_| {
            ApiError::framework(
                400,
                "Body is not valid JSON but content-type is set to 'application/json'",
            )
        })?;
        let put = digest_settings::parse_put(&value).map_err(|m| ApiError::framework(400, m))?;
        let owner = access.actor_user_id();
        let cx = DataContext::open(&state.database, &access).await?;
        let existing = digest_job::read_preference(&cx, owner)
            .await
            .map_err(internal)?;
        let next = put.apply(&existing);
        let why = unavailable(&state, &cx, &access).await?;
        if let (true, Some(why)) = (next.enabled, why) {
            return Err(ApiError::http(422, why.refusal()));
        }
        digest_settings::write_preference(&cx, &next)
            .await
            .map_err(internal)?;
        // The schedule follows the saved setting right away. A failure here drops the save.
        if let Some(queue) = state.queue.get() {
            digest_job::reconcile_schedule(queue, owner, &next)
                .await
                .map_err(internal)?;
        }
        cx.commit().await?;
        Ok::<_, ApiError>(json!({"digest": digest_settings::dto(&next, why)}))
    }
    .await;
    answer(outcome)
}

fn answer(outcome: Result<Value, ApiError>) -> Response {
    match outcome {
        Ok(body) => json_reply(200, &body),
        Err(error) => axum::response::IntoResponse::into_response(error),
    }
}
