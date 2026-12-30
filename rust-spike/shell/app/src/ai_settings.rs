//! Native AI settings. All table access runs as the authenticated account.
//! Legacy parity: packages/ai/src/routes.ts and repository.ts. Discovery is deliberately
//! limited to the compatible-endpoint form in the agreed P1 screen.
use axum::{
    body::Bytes,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, put},
    Extension, Json, Router,
};
use safety_core::diag;
use safety_core::{
    access::AccessContext,
    db::{DataContext, Database},
    secret::{Secret, SecretCipher, SecretFields},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{path::PathBuf, sync::Arc, time::Duration};
use uuid::Uuid;

pub const MODEL_KEY: &str = "chat.modelOverride";
pub const OVERRIDE_KEY: &str = "ai.chat_model_override.enabled";
pub struct Settings {
    pub database: Database,
    pub cipher: Option<Arc<SecretCipher>>,
    pub runner: Option<PathBuf>,
}
pub fn routes(settings: Settings) -> Router {
    let settings = Arc::new(settings);
    Router::new()
        .route("/api/ai/providers", get(read).post(add))
        .route("/api/ai/models", get(read))
        .route("/api/ai/models/refresh", axum::routing::post(refresh))
        .route("/api/ai/chat-model-override", put(choose))
        .route("/api/ai/chat-default", put(choose_default))
        .with_state(settings.clone())
        .merge(crate::agent_signin::routes(settings))
}
pub(crate) fn failure(status: StatusCode, message: &'static str) -> Response {
    (status, Json(json!({"message":message}))).into_response()
}
pub(crate) fn unavailable() -> Response {
    failure(
        StatusCode::SERVICE_UNAVAILABLE,
        "AI settings could not be read or saved. Try again.",
    )
}
pub async fn overrides_enabled(cx: &DataContext) -> Result<bool, tokio_postgres::Error> {
    Ok(cx
        .db()
        .query_opt(
            "SELECT value FROM app.instance_settings WHERE key=$1",
            &[&OVERRIDE_KEY],
        )
        .await?
        .is_some_and(|row| row.get::<_, Value>(0)["value"].as_bool() == Some(true)))
}
/// The saved entry behind a model, read as five columns for `row_ready`.
const ENTRY_COLUMNS: &str =
    "p.acp_agent_id, p.provider_kind::text, p.auth_method, p.encrypted_credential, p.owner_user_id";

/// Whether chat can run the entry whose five columns start at `at`.
fn row_ready(row: &tokio_postgres::Row, at: usize, settings: &Settings) -> bool {
    let stored: Value = row.get(at + 3);
    let entry = crate::runner_config::Entry {
        agent: row.get(at),
        kind: row.get(at + 1),
        auth: row.get(at + 2),
        stored: &stored,
        owner: row.get(at + 4),
    };
    crate::runner_config::ready(
        &entry,
        settings.runner.as_deref(),
        settings.cipher.as_deref(),
    )
}

async fn model_ready(cx: &DataContext, settings: &Settings, id: Uuid) -> anyhow::Result<bool> {
    let row = cx
        .db()
        .query_opt(
            format!("SELECT {ENTRY_COLUMNS} FROM app.ai_configured_models m JOIN app.ai_provider_configs p ON p.id=m.provider_config_id WHERE m.id=$1").as_str(),
            &[&id],
        )
        .await?;
    Ok(row.is_some_and(|row| row_ready(&row, 0, settings)))
}

pub(crate) async fn view(settings: &Settings, access: &AccessContext) -> anyhow::Result<Value> {
    let cx = DataContext::open(&settings.database, access)
        .await
        .map_err(|_| anyhow::anyhow!("Database unavailable"))?;
    let providers = cx.db().query("SELECT id, display_name, base_url, auth_method FROM app.ai_provider_configs WHERE status='active' AND purpose='assistant' ORDER BY display_name,id", &[]).await?;
    let admin: bool = cx
        .db()
        .query_one("SELECT app.current_actor_is_admin()", &[])
        .await?
        .get(0);
    let override_enabled = overrides_enabled(&cx).await?;
    let mut models = cx.db().query(format!("SELECT m.id, m.display_name, p.display_name, m.status='disabled', {ENTRY_COLUMNS} FROM app.ai_configured_models m JOIN app.ai_provider_configs p ON p.id=m.provider_config_id WHERE p.status='active' AND p.purpose='assistant' AND (m.allow_user_override OR (m.owner_user_id=$1 AND app.current_actor_is_admin())) AND 'chat'=ANY(m.capabilities) AND (m.status='active' OR (m.status='disabled' AND m.owner_user_id=$1 AND app.current_actor_is_admin())) ORDER BY p.display_name,m.display_name,m.id").as_str(), &[&access.actor_user_id()]).await?;
    // The picker lists only models chat can run now.
    models.retain(|row| row_ready(row, 4, settings));
    if !override_enabled && !admin {
        models.clear();
    }
    let selected = cx
        .db()
        .query_opt(
            "SELECT value_json FROM app.preferences WHERE key=$1 AND owner_user_id=$2",
            &[
                &if admin {
                    "ai.admin_pinned_model_id"
                } else {
                    MODEL_KEY
                },
                &access.actor_user_id(),
            ],
        )
        .await?
        .map(|r| r.get::<_, Value>(0))
        .filter(|value| {
            models.iter().any(|row| {
                !row.get::<_, bool>(3)
                    && value.as_str() == Some(row.get::<_, Uuid>(0).to_string().as_str())
            })
        });
    cx.commit()
        .await
        .map_err(|_| anyhow::anyhow!("Database unavailable"))?;
    let chat_ready = crate::runner_config::preview_choice(
        &settings.database,
        access,
        settings.runner.as_deref(),
    )
    .await
    .is_some_and(|choice| choice.ready);
    Ok(
        json!({"chatReady":chat_ready,"providers":providers.iter().map(|r|json!({"id":r.get::<_,Uuid>(0),"name":r.get::<_,String>(1),"address":r.get::<_,Option<String>>(2),"authMethod":r.get::<_,String>(3)})).collect::<Vec<_>>(),"models":models.iter().map(|r|json!({"id":r.get::<_,Uuid>(0),"name":r.get::<_,String>(1),"provider":r.get::<_,String>(2),"needsActivation":r.get::<_,bool>(3)})).collect::<Vec<_>>(),"selectedModelId":selected,"canAddProvider":admin,"credentialStorageReady":settings.cipher.is_some(),"overrideEnabled":override_enabled,"localSocketsOpen":!moss_agents::confine::local_sockets_closed(settings.runner.as_deref())}),
    )
}
async fn read(
    State(settings): State<Arc<Settings>>,
    Extension(access): Extension<AccessContext>,
) -> Response {
    match view(&settings, &access).await {
        Ok(v) => Json(v).into_response(),
        Err(_) => unavailable(),
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NewProvider {
    name: String,
    address: String,
    api_key: String,
}
fn endpoint(address: &str) -> Option<reqwest::Url> {
    let mut url = reqwest::Url::parse(address).ok()?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    if !moss_module_host::ai::valid_endpoint_url(address) {
        return None;
    }
    let path = url.path().trim_end_matches('/').trim_end_matches("/v1");
    url.set_path(&format!("{path}/v1/models"));
    Some(url)
}
pub(crate) fn seal_credential(cipher: &SecretCipher, key: Secret) -> Value {
    cipher.seal(&SecretFields::new().with("apiKey", key))
}

// No provider error body is returned: it may echo the submitted credential.
pub(crate) async fn discover(address: &str, key: &Secret) -> anyhow::Result<Vec<String>> {
    let found = discover_models(address, key).await;
    match &found {
        Ok(ids) => diag::note(
            "model-discovery",
            "model-list-read",
            &[("models", &ids.len().to_string())],
        ),
        Err(error) => {
            // Only fixed phrases go to the log, never the error text.
            let reason = match error.downcast_ref::<reqwest::Error>() {
                Some(e) if e.is_timeout() => "the provider did not answer in 20 seconds",
                Some(e) if e.is_connect() => "could not connect to the provider",
                Some(_) => "the request to the provider failed",
                None => match error.to_string().as_str() {
                    "Invalid endpoint" => "the provider address is not allowed",
                    "Discovery failed" => "the provider returned an error status",
                    "Model list too large" | "Too many models" => "the model list was too large",
                    "Missing model list" | "Invalid model list" => {
                        "the model list had the wrong shape"
                    }
                    "No models available" => "the provider listed no models",
                    _ => "the model list could not be read",
                },
            };
            diag::fail("model-discovery", "model-list-failed", reason);
        }
    }
    found
}
async fn discover_models(address: &str, key: &Secret) -> anyhow::Result<Vec<String>> {
    let url = endpoint(address).ok_or_else(|| anyhow::anyhow!("Invalid endpoint"))?;
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(20))
        .build()?;
    let mut authorization =
        reqwest::header::HeaderValue::from_str(&format!("Bearer {}", key.expose_secret()))?;
    authorization.set_sensitive(true);
    let mut response = client
        .get(url)
        .header(reqwest::header::AUTHORIZATION, authorization)
        .header("anthropic-version", "2023-06-01")
        .header("anthropic-beta", "oauth-2025-04-20")
        .send()
        .await?;
    if !response.status().is_success() {
        diag::fail_with(
            "model-discovery",
            "model-list-refused",
            "the provider refused the model list request",
            &[("status", response.status().as_str())],
        );
    }
    anyhow::ensure!(response.status().is_success(), "Discovery failed");
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        anyhow::ensure!(
            bytes.len() + chunk.len() <= 1024 * 1024,
            "Model list too large"
        );
        bytes.extend_from_slice(&chunk);
    }
    let value: Value = serde_json::from_slice(&bytes)?;
    let rows = value["data"]
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("Missing model list"))?;
    anyhow::ensure!(rows.len() <= 2000, "Too many models");
    let mut ids: Vec<String> = rows
        .iter()
        .filter_map(|row| row["id"].as_str())
        .filter(|id| !id.trim().is_empty() && id.len() <= 256 && !id.chars().any(char::is_control))
        .map(str::to_owned)
        .collect();
    if !key.expose_secret().is_empty() {
        anyhow::ensure!(
            !ids.iter().any(|id| id.contains(key.expose_secret())),
            "Invalid model list"
        );
    }
    ids.sort();
    ids.dedup();
    anyhow::ensure!(!ids.is_empty(), "No models available");
    Ok(ids)
}
async fn add(
    State(settings): State<Arc<Settings>>,
    Extension(access): Extension<AccessContext>,
    body: Bytes,
) -> Response {
    let Some(cipher) = settings.cipher.as_ref() else {
        return failure(
            StatusCode::SERVICE_UNAVAILABLE,
            "AI connections aren't available on this install yet.",
        );
    };
    let Ok(input) = serde_json::from_slice::<NewProvider>(&body) else {
        return failure(
            StatusCode::BAD_REQUEST,
            "Enter a name, address and API key.",
        );
    };
    if input.name.trim().is_empty()
        || input.name.len() > 128
        || input.api_key.len() > 16384
        || endpoint(&input.address).is_none()
    {
        return failure(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Check the name and address. Use HTTPS, or HTTP on this computer.",
        );
    }
    let Ok(cx) = DataContext::open(&settings.database, &access).await else {
        return unavailable();
    };
    // Keep the legacy administrator configuration permission; RLS remains the write authority.
    if !cx
        .db()
        .query_one("SELECT app.current_actor_is_admin()", &[])
        .await
        .is_ok_and(|r| r.get::<_, bool>(0))
    {
        return failure(
            StatusCode::FORBIDDEN,
            "Ask an administrator to add a provider.",
        );
    }
    if !input.api_key.is_empty()
        && (input.name.contains(&input.api_key) || input.address.contains(&input.api_key))
    {
        return failure(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Keep the API key in its own field.",
        );
    }
    drop(cx);
    let key = Secret::new(input.api_key);
    let Ok(models) = discover(&input.address, &key).await else {
        return failure(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The model list could not be read. Check the address and key, then try again.",
        );
    };
    let Ok(cx) = DataContext::open(&settings.database, &access).await else {
        return unavailable();
    };
    let sealed = seal_credential(cipher, key);
    let provider = Uuid::new_v4();
    let result = async {
        cx.db().execute("INSERT INTO app.ai_provider_configs(id,owner_user_id,provider_kind,display_name,base_url,encrypted_credential) VALUES($1,$2,'openai-compatible',$3,$4,$5)", &[&provider,&access.actor_user_id(),&input.name.trim(),&input.address.trim_end_matches('/'),&sealed]).await?;
        for model in models {
            cx.db().execute("INSERT INTO app.ai_configured_models(id,provider_config_id,owner_user_id,provider_model_id,display_name,capabilities,status) VALUES($1,$2,$3,$4,$4,ARRAY['chat'],'disabled')", &[&Uuid::new_v4(),&provider,&access.actor_user_id(),&model]).await?;
        }
        safety_core::server_log::record(&cx, safety_core::server_log::AI_PROVIDER_ADDED, safety_core::server_log::Target::Setting("ai_provider"), json!({})).await.map_err(|_| anyhow::anyhow!("Server log unavailable"))?;
        cx.commit().await.map_err(|_|anyhow::anyhow!("Database unavailable"))?;
        Ok::<_,anyhow::Error>(())
    }.await;
    if result.is_err() {
        return unavailable();
    }
    read(State(settings), Extension(access)).await
}
const REFUSED: &str = "the model is locked, unavailable, or its provider is not signed in";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Choice {
    model_id: Option<Uuid>,
}
/// The agent a Claude or Codex sign-in chats through. Chat runs that program, not an HTTP endpoint.
async fn sign_in_agent(settings: &Settings, access: &AccessContext, id: Uuid) -> Option<String> {
    let cx = DataContext::open(&settings.database, access).await.ok()?;
    cx.db()
        .query_opt("SELECT p.acp_agent_id FROM app.ai_configured_models m JOIN app.ai_provider_configs p ON p.id=m.provider_config_id WHERE m.id=$1 AND p.auth_method='cli' AND p.acp_agent_id IN ('claude-acp','codex-acp')", &[&id])
        .await
        .ok()
        .flatten()
        .map(|row| row.get(0))
}
pub(crate) async fn choose_default(
    State(settings): State<Arc<Settings>>,
    Extension(access): Extension<AccessContext>,
    body: Bytes,
) -> Response {
    let Ok(choice) = serde_json::from_slice::<Choice>(&body) else {
        return failure(StatusCode::BAD_REQUEST, "Choose a model from the list.");
    };
    // Summaries always go over HTTP. A sign-in chats through its agent program, so a failed probe
    // only withholds summaries from it. Codex has no HTTP path to probe.
    let mut summarizes = false;
    if let Some(id) = choice.model_id {
        let Some(cipher) = &settings.cipher else {
            return unavailable();
        };
        let agent = sign_in_agent(&settings, &access, id).await;
        summarizes = agent.as_deref() != Some("codex-acp")
            && crate::module_ai::probe(settings.database.clone(), cipher.clone(), &access, id)
                .await
                .is_ok();
        if agent.is_none() && !summarizes {
            diag::fail(
                "ai-settings",
                "model-choice-refused",
                "the model did not answer the chat and summary checks",
            );
            return failure(StatusCode::UNPROCESSABLE_ENTITY,"That model did not answer the chat and summary checks. Choose another model or try again.");
        }
        if agent.is_some() && !summarizes {
            diag::note(
                "ai-settings",
                "model-chat-only",
                &[("reason", "the sign-in did not answer the summary check")],
            );
        }
    }
    let Ok(cx) = DataContext::open(&settings.database, &access).await else {
        return unavailable();
    };
    let result = async {
        anyhow::ensure!(cx.db().query_one("SELECT app.current_actor_is_admin()", &[]).await?.get::<_,bool>(0), "Administrator required");
        if let Some(id) = choice.model_id {
            let row = cx.db().query_opt("SELECT m.id FROM app.ai_configured_models m JOIN app.ai_provider_configs p ON p.id=m.provider_config_id WHERE m.id=$1 AND m.owner_user_id=$2 AND p.status='active' AND p.purpose='assistant' AND 'chat'=ANY(m.capabilities)", &[&id,&access.actor_user_id()]).await?;
            anyhow::ensure!(row.is_some(), "Model unavailable");
            anyhow::ensure!(model_ready(&cx, &settings, id).await?, "Provider not signed in");
            cx.db().execute("UPDATE app.ai_configured_models m SET status='active',capabilities=CASE WHEN $2 THEN ARRAY['chat','summarization','json'] ELSE ARRAY['chat'] END,updated_at=now() WHERE id=$1", &[&id,&summarizes]).await?;
        }
        for (key,value) in [("ai.admin_pinned_model_id",json!(choice.model_id)), ("ai.admin_pinned_provider_id",Value::Null)] {
            cx.db().execute("INSERT INTO app.preferences(owner_user_id,key,value_json) VALUES($1,$2,$3) ON CONFLICT(owner_user_id,key) DO UPDATE SET value_json=EXCLUDED.value_json,revision=app.preferences.revision+1,updated_at=now()", &[&access.actor_user_id(),&key,&value]).await?;
        }
        safety_core::server_log::record(&cx, safety_core::server_log::AI_CHAT_MODEL, safety_core::server_log::Target::Setting("chat_default"), json!({})).await.map_err(|_| anyhow::anyhow!("Server log unavailable"))?;
        cx.commit().await.map_err(|_| anyhow::anyhow!("Database unavailable"))?;
        Ok::<_,anyhow::Error>(())
    }.await;
    if result.is_err() {
        diag::fail("ai-settings", "model-choice-refused", REFUSED);
        return failure(
            StatusCode::UNPROCESSABLE_ENTITY,
            "That model is unavailable for your account.",
        );
    }
    if let Some(runner) = &settings.runner {
        crate::runner_config::sync(&settings.database, runner, &access).await;
    }
    read(State(settings), Extension(access)).await
}
async fn choose(
    State(settings): State<Arc<Settings>>,
    Extension(access): Extension<AccessContext>,
    body: Bytes,
) -> Response {
    let Ok(choice) = serde_json::from_slice::<Choice>(&body) else {
        return failure(StatusCode::BAD_REQUEST, "Choose a model from the list.");
    };
    let Ok(cx) = DataContext::open(&settings.database, &access).await else {
        return unavailable();
    };
    let result = async {
        let locks = cx.db().query("SELECT value_json FROM app.preferences WHERE owner_user_id=$1 AND key=ANY($2::text[])", &[&access.actor_user_id(), &vec!["ai.admin_pinned_model_id", "ai.admin_pinned_provider_id"]]).await?;
        anyhow::ensure!(!locks.iter().any(|r| !r.get::<_, Value>(0).is_null()), "Model locked");
        if let Some(id)=choice.model_id {
            anyhow::ensure!(overrides_enabled(&cx).await?, "Personal model choice disabled");
            let row=cx.db().query_opt("SELECT m.id FROM app.ai_configured_models m JOIN app.ai_provider_configs p ON p.id=m.provider_config_id WHERE m.id=$1 AND p.status='active' AND p.purpose='assistant' AND m.allow_user_override AND 'chat'=ANY(m.capabilities) AND (m.status='active' OR (m.status='disabled' AND m.owner_user_id=$2 AND app.current_actor_is_admin()))",&[&id,&access.actor_user_id()]).await?;
            anyhow::ensure!(row.is_some(),"Model unavailable");
            anyhow::ensure!(model_ready(&cx, &settings, id).await?, "Provider not signed in");
            // The administrator explicitly enables a discovered model for chat when saving it.
            cx.db().execute("UPDATE app.ai_configured_models SET status='active',updated_at=now() WHERE id=$1 AND owner_user_id=$2 AND status='disabled' AND app.current_actor_is_admin()", &[&id,&access.actor_user_id()]).await?;
        }
        cx.db().execute("INSERT INTO app.preferences(owner_user_id,key,value_json) VALUES($1,$2,$3) ON CONFLICT(owner_user_id,key) DO UPDATE SET value_json=EXCLUDED.value_json,revision=app.preferences.revision+1,updated_at=now()",&[&access.actor_user_id(),&MODEL_KEY,&json!(choice.model_id)]).await?;
        cx.commit().await.map_err(|_|anyhow::anyhow!("Database unavailable"))?;
        Ok::<_,anyhow::Error>(())
    }.await;
    if result.is_err() {
        diag::fail("ai-settings", "model-choice-refused", REFUSED);
        return failure(
            StatusCode::UNPROCESSABLE_ENTITY,
            "That model is unavailable or locked by an administrator. Reload the list and choose again.",
        );
    }
    if let Some(runner) = &settings.runner {
        crate::runner_config::sync(&settings.database, runner, &access).await;
    }
    read(State(settings), Extension(access)).await
}

async fn refresh(
    State(settings): State<Arc<Settings>>,
    Extension(access): Extension<AccessContext>,
) -> Response {
    let Some(cipher) = &settings.cipher else {
        return unavailable();
    };
    let Ok(cx) = DataContext::open(&settings.database, &access).await else {
        return unavailable();
    };
    let Ok(row) = cx
        .db()
        .query_one("SELECT app.current_actor_is_admin()", &[])
        .await
    else {
        return unavailable();
    };
    if !row.get::<_, bool>(0) {
        return failure(
            StatusCode::FORBIDDEN,
            "Only an administrator can refresh models.",
        );
    }
    let Ok(rows)=cx.db().query("SELECT id,base_url,encrypted_credential FROM app.ai_provider_configs WHERE owner_user_id=$1 AND status='active' AND purpose='assistant' AND acp_agent_id IS DISTINCT FROM 'codex-acp' ORDER BY id LIMIT 32",&[&access.actor_user_id()]).await else{return unavailable();};
    if cx.commit().await.is_err() {
        return unavailable();
    }
    for row in rows {
        let id: Uuid = row.get(0);
        let Some(address) = row.get::<_, Option<String>>(1) else {
            continue;
        };
        let Ok(fields) = cipher.open(&row.get::<_, Value>(2)) else {
            return unavailable();
        };
        let Some(key) = fields.get("apiKey") else {
            return unavailable();
        };
        let Ok(models) = discover(&address, key).await else {
            return failure(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Models could not be refreshed. Check the connection and try again.",
            );
        };
        let Ok(cx) = DataContext::open(&settings.database, &access).await else {
            return unavailable();
        };
        for model in models {
            if cx.db().execute("INSERT INTO app.ai_configured_models(id,provider_config_id,owner_user_id,provider_model_id,display_name,capabilities,status) SELECT $1,id,owner_user_id,$3,$3,ARRAY['chat'],'disabled' FROM app.ai_provider_configs WHERE id=$2 AND owner_user_id=$4 AND status='active' ON CONFLICT(owner_user_id,provider_config_id,provider_model_id) DO NOTHING",&[&Uuid::new_v4(),&id,&model,&access.actor_user_id()]).await.is_err(){return unavailable();}
        }
        if cx.commit().await.is_err() {
            return unavailable();
        }
    }
    read(State(settings), Extension(access)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn provider_credential_is_sealed_before_storage() {
        let cipher = SecretCipher::ai(&crate::modules::ai_keyring_env(&"ab".repeat(32))).unwrap();
        let sealed = seal_credential(&cipher, Secret::new("disposable-proof-value"));
        assert!(
            !sealed.to_string().contains("disposable-proof-value"),
            "plaintext storage refused"
        );
        let opened = cipher.open(&sealed).unwrap();
        assert!(opened
            .get("apiKey")
            .unwrap()
            .matches("disposable-proof-value"));
    }
    #[test]
    fn discovery_url_rejects_credentials_and_plaintext_remote_addresses() {
        for address in [
            "http://remote.example",
            "https://user:password@service.example",
            "https://service.example?key=secret",
            "https://service.example#secret",
            "file:///tmp/file",
        ] {
            assert!(endpoint(address).is_none());
        }
        assert_eq!(
            endpoint("https://service.example/v1/").unwrap().as_str(),
            "https://service.example/v1/models"
        );
        assert_eq!(
            endpoint("http://127.0.0.1:5180/prefix").unwrap().as_str(),
            "http://127.0.0.1:5180/prefix/v1/models"
        );
    }
}
