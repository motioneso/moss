//! Where the instance's embedding endpoint is set, stored and read.
//!
//! The endpoint address, model name and model version are plain instance settings. The
//! credential is sealed with the instance key and kept in its own file under the data folder.
//! It is never returned by any route and never passes through a module's guest code.
use anyhow::Result;
use async_trait::async_trait;
use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Extension, Json, Router,
};
use moss_module_host::ai::{
    valid_endpoint_url, EmbeddingActivity, EmbeddingCall, EmbeddingEndpoint, EmbeddingStore,
    OnDeviceEmbedder, DEFAULT_EMBEDDING_MODEL, NOT_SET_UP,
};
use moss_on_device::{OnDevice, Status};
use moss_platform_contracts::Actor;
use safety_core::{
    access::AccessContext,
    db::{DataContext, Database},
    secret::{Secret, SecretCipher, SecretFields},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
    time::Duration,
};

/// Legacy runtime config names. The Rust server stores the same two, and adds the three below.
const PROVIDER: &str = "ai.embed_provider";
const MODEL: &str = "ai.embed_model";
const URL: &str = "ai.embed_endpoint_url";
const VERSION: &str = "ai.embed_model_version";
/// Value of the provider setting once an endpoint is chosen. The legacy values are "local" and
/// "stub".
const ENDPOINT: &str = "endpoint";
/// Value of the provider setting when the search model runs inside this server.
const DEVICE: &str = "device";
/// Saved when an admin turns embeddings off, so the server file is not used instead.
const OFF: &str = "none";
const CREDENTIAL_FILE: &str = "embedding-credential.json";

/// One search model per server process, shared by every account and every route.
fn shared_device(data: &Path) -> Arc<OnDevice> {
    static DEVICE_MODEL: OnceLock<Arc<OnDevice>> = OnceLock::new();
    DEVICE_MODEL
        .get_or_init(|| Arc::new(OnDevice::new(&data.join("models"))))
        .clone()
}

struct DeviceEmbedder(Arc<OnDevice>);
impl OnDeviceEmbedder for DeviceEmbedder {
    fn embed(&self, text: &str, timeout: Duration) -> Result<Vec<f32>, String> {
        self.0.embed(text, timeout).map_err(|e| e.0)
    }
}

pub struct EmbeddingConfig {
    device: Arc<OnDevice>,
    server_endpoint: bool,
    database: Database,
    cipher: SecretCipher,
    file: PathBuf,
}

impl EmbeddingConfig {
    pub fn new(
        database: Database,
        connector_key: &str,
        data: &Path,
        server_endpoint: bool,
    ) -> Result<Self> {
        Ok(Self {
            device: shared_device(data),
            server_endpoint,
            database,
            cipher: SecretCipher::connectors(&crate::modules::connector_keyring_env(connector_key))
                .map_err(|_| anyhow::anyhow!("Invalid module connector key"))?,
            file: data.join(CREDENTIAL_FILE),
        })
    }

    /// True when the server file names an endpoint that is used while nothing is chosen.
    fn has_server_endpoint(&self) -> bool {
        self.server_endpoint
    }

    async fn read(&self, access: &AccessContext) -> Result<Stored> {
        let cx = DataContext::open(&self.database, access)
            .await
            .map_err(|_| anyhow::anyhow!("Database unavailable"))?;
        let rows = cx
            .db()
            .query(
                "SELECT key, value FROM app.instance_settings WHERE key = ANY($1)",
                &[&vec![PROVIDER, MODEL, URL, VERSION]],
            )
            .await?;
        cx.commit()
            .await
            .map_err(|_| anyhow::anyhow!("Database unavailable"))?;
        let mut stored = Stored::default();
        for row in rows {
            let value = row.get::<_, Value>(1).as_str().map(str::to_owned);
            match row.get::<_, String>(0).as_str() {
                PROVIDER => stored.provider = value,
                MODEL => stored.model = value,
                URL => stored.url = value,
                VERSION => stored.version = value,
                _ => {}
            }
        }
        Ok(stored)
    }

    fn credential(&self) -> Result<Option<Secret>> {
        let Ok(text) = std::fs::read_to_string(&self.file) else {
            return Ok(None);
        };
        let fields = self
            .cipher
            .open(&serde_json::from_str(&text)?)
            .map_err(|_| anyhow::anyhow!("The embedding credential cannot be read"))?;
        Ok(fields
            .get("apiKey")
            .map(|k| Secret::new(k.expose_secret().to_owned())))
    }

    fn save_credential(&self, key: Option<&str>) -> Result<()> {
        let Some(key) = key else {
            return match std::fs::remove_file(&self.file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
                _ => Ok(()),
            };
        };
        let sealed = self
            .cipher
            .seal(&SecretFields::new().with("apiKey", Secret::new(key.to_owned())));
        // On Windows the database helper keeps the data folder open in a way that refuses a plain
        // rename, so the shared writer (retry, then in-place fallback) does the replace.
        moss_network::config::private_write(&self.file, sealed.to_string().as_bytes())
            .map_err(anyhow::Error::msg)?;
        Ok(())
    }
}

/// The search model runs on this server when the owner chose it, and also when nothing has been
/// chosen and the server file names no endpoint.
fn uses_device(stored: &Stored, has_fallback: bool) -> bool {
    match stored.provider.as_deref() {
        Some(DEVICE) => true,
        Some(ENDPOINT) | Some(OFF) => false,
        _ => !has_fallback,
    }
}

#[derive(Default)]
struct Stored {
    provider: Option<String>,
    model: Option<String>,
    url: Option<String>,
    version: Option<String>,
}

/// Reads the endpoint the owner set in the app, and falls back to the server's modules file
/// when none is set there.
pub struct SettingsEmbeddings {
    pub settings: Arc<EmbeddingConfig>,
    pub fallback: Option<moss_module_host::ai::FixedEmbeddings>,
}

#[async_trait]
impl EmbeddingStore for SettingsEmbeddings {
    async fn on_device(&self, actor: Actor) -> Result<Option<Arc<dyn OnDeviceEmbedder>>> {
        let stored = self
            .settings
            .read(&AccessContext::new(actor.user_id(), "module-embedding"))
            .await
            .map_err(|_| anyhow::anyhow!(NOT_SET_UP))?;
        Ok(uses_device(&stored, self.fallback.is_some()).then(|| {
            Arc::new(DeviceEmbedder(self.settings.device.clone())) as Arc<dyn OnDeviceEmbedder>
        }))
    }

    async fn for_actor(&self, actor: Actor) -> Result<EmbeddingEndpoint> {
        let stored = self
            .settings
            .read(&AccessContext::new(actor.user_id(), "module-embedding"))
            .await
            .map_err(|_| anyhow::anyhow!(NOT_SET_UP))?;
        let url = match (stored.provider.as_deref(), stored.url) {
            (Some(ENDPOINT), Some(url)) => url,
            (Some(OFF), _) => anyhow::bail!(NOT_SET_UP),
            _ => {
                return match &self.fallback {
                    Some(fixed) => fixed.for_actor(actor).await,
                    None => anyhow::bail!(NOT_SET_UP),
                }
            }
        };
        Ok(EmbeddingEndpoint {
            url: url.parse().map_err(|_| anyhow::anyhow!(NOT_SET_UP))?,
            model: stored
                .model
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| DEFAULT_EMBEDDING_MODEL.to_owned()),
            version: stored.version.filter(|v| !v.is_empty()),
            credential: self
                .settings
                .credential()?
                .unwrap_or_else(|| Secret::new(String::new())),
        })
    }
}

/// Writes one model activity row per model call (embedding, transcription or answer). The row
/// holds the model name, fixed words, the outcome and token counts, never any text.
pub struct ActivityRows {
    pub database: Database,
}

#[async_trait]
impl EmbeddingActivity for ActivityRows {
    async fn record(&self, call: EmbeddingCall) {
        let write = async {
            let cx = DataContext::open(
                &self.database,
                &AccessContext::new(call.actor, "embedding-activity"),
            )
            .await
            .map_err(|_| anyhow::anyhow!("Database unavailable"))?;
            let facts = call.tools.map(|n| json!({ "tools": n }));
            let id: uuid::Uuid = cx
                .db()
                .query_one(
                    "INSERT INTO app.moss_model_activity_log (owner_user_id, kind, action, outcome, model_name, result, \
                     action_code, failure_code, duration_ms, input_tokens, output_tokens, turn_id, fact_counts) \
                     VALUES (app.current_actor_user_id(), $5, $1, $2, $3, $4, $6, $7, $8, $9, $10, $11, $12) RETURNING id",
                    &[
                        &call.action,
                        &call.outcome,
                        &call.model.chars().take(200).collect::<String>(),
                        &call.result.chars().take(500).collect::<String>(),
                        &(if call.kind.is_empty() { "embedding" } else { call.kind }),
                        &call.action_code,
                        &call.failure_code,
                        &call.duration_ms,
                        &call.input_tokens,
                        &call.output_tokens,
                        &call.turn_id.as_ref().map(|t| t.chars().take(128).collect::<String>()),
                        &facts,
                    ],
                )
                .await?
                .get(0);
            if let Some(detail) = &call.detail {
                cx.db()
                    .execute(
                        "INSERT INTO app.moss_activity_detail (activity_id, owner_user_id, quote, steps) \
                         VALUES ($1, app.current_actor_user_id(), $2, $3)",
                        &[&id, &detail.quote.as_deref().map(quote_bound), &detail.steps],
                    )
                    .await?;
            }
            cx.commit()
                .await
                .map_err(|_| anyhow::anyhow!("Database unavailable"))?;
            anyhow::Ok(())
        };
        let _ = write.await;
    }
}

/// The quote column holds at most 2000 bytes, cut on a character edge.
fn quote_bound(text: &str) -> String {
    let mut end = text.len().min(2000);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

fn say(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

async fn require_admin(settings: &EmbeddingConfig, access: &AccessContext) -> Result<(), Response> {
    let refuse = || {
        say(
            StatusCode::FORBIDDEN,
            "Only the instance owner can set up embeddings",
        )
    };
    let cx = DataContext::open(&settings.database, access)
        .await
        .map_err(|_| refuse())?;
    let row = cx
        .db()
        .query_opt(
            "SELECT is_instance_admin FROM app.get_user_by_id($1::uuid)",
            &[&access.actor_user_id()],
        )
        .await
        .map_err(|_| refuse())?;
    match row {
        Some(row) if row.get::<_, bool>(0) => Ok(()),
        _ => Err(refuse()),
    }
}

pub fn routes(settings: Arc<EmbeddingConfig>) -> Router {
    Router::new()
        .route("/api/m/memory/embedding", get(show).put(save))
        .route("/api/m/memory/embedding/download", post(download))
        .with_state(settings)
}

async fn show(
    State(settings): State<Arc<EmbeddingConfig>>,
    Extension(access): Extension<AccessContext>,
) -> Response {
    if let Err(refused) = require_admin(&settings, &access).await {
        return refused;
    }
    let Ok(stored) = settings.read(&access).await else {
        return say(
            StatusCode::SERVICE_UNAVAILABLE,
            "Embedding settings are unavailable",
        );
    };
    let set = stored.provider.as_deref() == Some(ENDPOINT) && stored.url.is_some();
    let device = uses_device(&stored, settings.has_server_endpoint());
    Json(json!({
        "provider": if set { ENDPOINT } else if device { DEVICE } else { OFF },
        "device": device_status(&settings.device),
        "set": set,
        "url": stored.url.filter(|_| set),
        "model": stored.model.filter(|_| set),
        "version": stored.version.filter(|_| set),
        "hasCredential": settings.file.is_file(),
        "defaultModel": DEFAULT_EMBEDDING_MODEL,
        "message": if set || device { Value::Null } else { json!(NOT_SET_UP) },
    }))
    .into_response()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Save {
    /// Empty or absent turns embeddings off again.
    url: Option<String>,
    model: Option<String>,
    version: Option<String>,
    /// Absent keeps the saved credential. An empty string removes it.
    api_key: Option<String>,
    /// Must be true, because the text of memory leaves the device when an endpoint is used.
    #[serde(default)]
    confirm_off_device: bool,
    /// Use the search model that runs inside this server. Needs no address and sends nothing
    /// off the device.
    #[serde(default)]
    on_device: bool,
}

/// The model's state in words and numbers a screen can show. It holds no text, address or path.
fn device_status(device: &OnDevice) -> Value {
    match device.status() {
        Status::NotDownloaded => json!({"state": "notDownloaded"}),
        Status::Downloading {
            done,
            total,
            waiting,
        } => json!({
            "state": "downloading",
            "percent": if total == 0 { 0 } else { done.saturating_mul(100) / total },
            "waiting": waiting,
        }),
        Status::Ready => json!({"state": "ready"}),
        Status::Failed(message) => json!({"state": "failed", "message": message}),
    }
}

async fn download(
    State(settings): State<Arc<EmbeddingConfig>>,
    Extension(access): Extension<AccessContext>,
) -> Response {
    if let Err(refused) = require_admin(&settings, &access).await {
        return refused;
    }
    settings.device.start_download(true);
    show(State(settings), Extension(access)).await
}

fn plain(value: &Option<String>, limit: usize) -> Option<String> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty() && v.len() <= limit && !v.chars().any(char::is_control))
        .map(str::to_owned)
}

async fn save(
    State(settings): State<Arc<EmbeddingConfig>>,
    Extension(access): Extension<AccessContext>,
    Json(input): Json<Save>,
) -> Response {
    if let Err(refused) = require_admin(&settings, &access).await {
        return refused;
    }
    let url = plain(&input.url, 2048);
    if input.on_device && input.url.as_deref().is_some_and(|u| !u.trim().is_empty()) {
        return say(
            StatusCode::BAD_REQUEST,
            "Choose either this device or an address, not both",
        );
    }
    if let Some(url) = &url {
        if !valid_endpoint_url(url) {
            return say(
                StatusCode::BAD_REQUEST,
                "Enter a web address that starts with http or https",
            );
        }
        if !input.confirm_off_device {
            return say(
                StatusCode::BAD_REQUEST,
                "Confirm that memory text will be sent to this address before saving",
            );
        }
    } else if input.url.as_deref().is_some_and(|u| !u.trim().is_empty()) {
        return say(
            StatusCode::BAD_REQUEST,
            "Enter a web address that starts with http or https",
        );
    }
    let model = plain(&input.model, 200);
    let version = plain(&input.version, 64);
    if (input.model.as_deref().is_some_and(|m| !m.trim().is_empty()) && model.is_none())
        || (input
            .version
            .as_deref()
            .is_some_and(|m| !m.trim().is_empty())
            && version.is_none())
    {
        return say(
            StatusCode::BAD_REQUEST,
            "The model name or version is not valid",
        );
    }
    let key = input.api_key.as_deref().map(str::trim);
    if key.is_some_and(|k| k.len() > 4096 || k.chars().any(char::is_control)) {
        return say(StatusCode::BAD_REQUEST, "The credential is not valid");
    }
    if let Some(new) = &url {
        let Ok(saved) = settings.read(&access).await else {
            return say(
                StatusCode::SERVICE_UNAVAILABLE,
                "Embedding settings are unavailable",
            );
        };
        if key.is_none() && settings.file.is_file() && saved.url.as_ref() != Some(new) {
            return say(
                StatusCode::BAD_REQUEST,
                "The address changed. Enter the key for the new address, or clear the key to use none",
            );
        }
    }
    let result: Result<()> = async {
        match (key, &url) {
            (_, None) | (Some(""), _) => settings.save_credential(None)?,
            (Some(k), _) => settings.save_credential(Some(k))?,
            (None, _) => {}
        }
        let cx = DataContext::open(&settings.database, &access)
            .await
            .map_err(|_| anyhow::anyhow!("Database unavailable"))?;
        let values: [(&str, Option<String>); 4] = [
            (
                PROVIDER,
                Some(
                    url.as_ref()
                        .map_or(if input.on_device { DEVICE } else { OFF }, |_| ENDPOINT)
                        .to_owned(),
                ),
            ),
            (MODEL, url.as_ref().and(model)),
            (URL, url.clone()),
            (VERSION, url.as_ref().and(version)),
        ];
        for (key, value) in values {
            let key: &str = key;
            match value {
                Some(value) => {
                    cx.db()
                        .execute(
                            "INSERT INTO app.instance_settings (key, value, updated_by_user_id) \
                         VALUES ($1, to_jsonb($2::text), $3) \
                         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, \
                           updated_by_user_id = EXCLUDED.updated_by_user_id, updated_at = now()",
                            &[&key, &value, &access.actor_user_id()],
                        )
                        .await?
                }
                None => {
                    cx.db()
                        .execute("DELETE FROM app.instance_settings WHERE key = $1", &[&key])
                        .await?
                }
            };
        }
        cx.commit()
            .await
            .map_err(|_| anyhow::anyhow!("Database unavailable"))?;
        Ok(())
    }
    .await;
    if result.is_ok() && input.on_device {
        settings.device.start_download(false);
    }
    match result {
        Ok(()) => show(State(settings), Extension(access)).await,
        Err(_) => say(
            StatusCode::SERVICE_UNAVAILABLE,
            "The embedding settings could not be saved",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use safety_core::db::RuntimeRole;
    use tokio_postgres::NoTls;

    fn env(name: &str) -> String {
        std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
    }

    /// Rows one person can read back through their own row-security view.
    async fn visible(
        database: &Database,
        who: uuid::Uuid,
    ) -> Vec<(String, String, Option<i32>, Option<i32>, Option<String>)> {
        let cx = DataContext::open(database, &AccessContext::new(who, "activity-proof"))
            .await
            .unwrap();
        let rows = cx
            .db()
            .query(
                "SELECT kind, model_name, input_tokens, output_tokens, action_code FROM app.moss_model_activity_log ORDER BY occurred_at, id",
                &[],
            )
            .await
            .unwrap();
        rows.iter()
            .map(|r| (r.get(0), r.get(1), r.get(2), r.get(3), r.get(4)))
            .collect()
    }

    /// Run only through the gate (needs the throwaway database).
    #[tokio::test]
    #[ignore]
    async fn answer_rows_hold_counts_and_stay_with_their_owner() {
        assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
        let (root, c) = tokio_postgres::connect(&env("JS48_BOOTSTRAP_URL"), NoTls)
            .await
            .unwrap();
        tokio::spawn(async move {
            let _ = c.await;
        });
        let (me, other) = (uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
        for id in [me, other] {
            root.execute(
                "INSERT INTO app.users(id,email,name,is_instance_admin) VALUES($1,$2,'Activity',false)",
                &[&id, &format!("{id}@example.test")],
            )
            .await
            .unwrap();
        }
        let database = Database::connect(&env("JS48_APP_URL"), 2, RuntimeRole::App)
            .await
            .unwrap();
        let rows = ActivityRows {
            database: database.clone(),
        };
        let answer = |input_tokens, output_tokens, model: &str| EmbeddingCall {
            actor: me,
            model: model.into(),
            action: "structured",
            outcome: "ok",
            result: "completed".into(),
            kind: "structured",
            action_code: Some("structured.task"),
            duration_ms: Some(7),
            input_tokens,
            output_tokens,
            ..Default::default()
        };
        rows.record(answer(Some(12), Some(5), "counted-model"))
            .await;
        rows.record(answer(None, None, "no-usage-model")).await;
        rows.record(EmbeddingCall {
            actor: me,
            model: "e".into(),
            action: "embed query",
            outcome: "ok",
            ..Default::default()
        })
        .await;

        // A saved chat turn: counts, tool count, and an owner-only detail with the question.
        rows.record(EmbeddingCall {
            actor: me,
            model: "chat-model".into(),
            action: "chat",
            outcome: "ok",
            result: "completed".into(),
            kind: "chat",
            action_code: Some("chat.answer"),
            input_tokens: Some(40),
            output_tokens: Some(9),
            turn_id: Some("turn-1".into()),
            tools: Some(2),
            detail: Some(moss_module_host::ai::ActivityDetail {
                quote: Some("what is on today".into()),
                steps: serde_json::json!([{"title": "Answer", "result": "Answered."}]),
            }),
            ..Default::default()
        })
        .await;
        let chat = root
            .query_one(
                "SELECT l.input_tokens, l.output_tokens, l.fact_counts->>'tools', d.quote \
                 FROM app.moss_model_activity_log l JOIN app.moss_activity_detail d ON d.owner_user_id=l.owner_user_id \
                 WHERE l.owner_user_id=$1 AND l.kind='chat'",
                &[&me],
            )
            .await
            .unwrap();
        assert_eq!(
            (
                chat.get::<_, Option<i32>>(0),
                chat.get::<_, Option<i32>>(1),
                chat.get::<_, Option<String>>(2),
                chat.get::<_, Option<String>>(3)
            ),
            (
                Some(40),
                Some(9),
                Some("2".into()),
                Some("what is on today".into())
            )
        );
        let other_detail: i64 = {
            let cx = DataContext::open(&database, &AccessContext::new(other, "activity-proof"))
                .await
                .unwrap();
            cx.db()
                .query_one("SELECT count(*) FROM app.moss_activity_detail", &[])
                .await
                .unwrap()
                .get(0)
        };
        assert_eq!(other_detail, 0);

        let mine = visible(&database, me).await;
        let mine: Vec<_> = mine.into_iter().filter(|r| r.0 != "chat").collect();
        assert_eq!(mine.len(), 3);
        assert_eq!(
            mine[0],
            (
                "structured".into(),
                "counted-model".into(),
                Some(12),
                Some(5),
                Some("structured.task".into())
            )
        );
        assert_eq!(
            mine[1],
            (
                "structured".into(),
                "no-usage-model".into(),
                None,
                None,
                Some("structured.task".into())
            )
        );
        // Embedding rows still land as before.
        assert_eq!(mine[2].0, "embedding");
        // Control: another person sees none of it.
        assert!(visible(&database, other).await.is_empty());
        // The row has an owner and no text columns beyond the fixed words.
        let owned: i64 = root
            .query_one("SELECT count(*) FROM app.moss_model_activity_log WHERE owner_user_id=$1 AND result IN ('completed','')", &[&me])
            .await
            .unwrap()
            .get(0);
        assert_eq!(owned, 4);
    }
}
