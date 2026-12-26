//! Shared-provider chat without putting the provider owner's secret in a member's agent.
//! The local bearer grants only the selected model's inference endpoints. Each request opens
//! the provider as the member (RLS still applies); upstream credentials stay in this process.
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::post,
    Router,
};
use safety_core::{
    access::AccessContext,
    db::{DataContext, Database},
    diag,
    secret::Secret,
};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{Mutex, OnceCell, Semaphore};
use uuid::Uuid;

const LIMIT: usize = 4 * 1024 * 1024;
const LIFETIME: Duration = Duration::from_secs(15 * 60);
#[derive(Clone)]
struct Grant {
    access: AccessContext,
    provider: Uuid,
    model: String,
    kind: &'static str,
    refreshed: Instant,
}
impl Grant {
    fn authorize(&mut self, uri: &Uri, body: &Value) -> Result<(), StatusCode> {
        if self.refreshed.elapsed() >= LIFETIME {
            return Err(StatusCode::UNAUTHORIZED);
        }
        if uri
            .query()
            .is_some_and(|query| self.kind != "claude" || query != "beta=true")
            || body["model"].as_str() != Some(&self.model)
            || !allowed_path(self.kind, uri.path())
        {
            return Err(StatusCode::FORBIDDEN);
        }
        // Idle expiry: model calls between tool approvals keep a long turn authorized.
        self.refreshed = Instant::now();
        Ok(())
    }
}
struct Relay {
    database: Database,
    root: PathBuf,
    address: String,
    client: reqwest::Client,
    grants: Mutex<HashMap<Uuid, Grant>>,
    requests: Semaphore,
}
static RELAY: OnceCell<Arc<Relay>> = OnceCell::const_new();

pub async fn credential(
    db: &Database,
    root: &Path,
    access: &AccessContext,
    choice: &crate::runner_config::Choice,
) -> anyhow::Result<Value> {
    anyhow::ensure!(
        matches!(choice.kind, "claude" | "opencode"),
        "Shared agent does not support a credential relay"
    );
    // Reject imported/unopenable subscription rows before issuing any member bearer.
    let provider = choice
        .provider
        .ok_or_else(|| anyhow::anyhow!("Provider unavailable"))?;
    let cx = DataContext::open(db, access)
        .await
        .map_err(|_| anyhow::anyhow!("Database unavailable"))?;
    let row = cx.db().query_opt("SELECT encrypted_credential,auth_method FROM app.ai_provider_configs WHERE id=$1 AND status='active'", &[&provider]).await?.ok_or_else(|| anyhow::anyhow!("Provider unavailable"))?;
    cx.commit()
        .await
        .map_err(|_| anyhow::anyhow!("Database unavailable"))?;
    let cipher = crate::runner_credential::cipher(root).ok();
    anyhow::ensure!(
        !crate::runner_credential::needs_sign_in(
            &row.get::<_, String>(1),
            &row.get(0),
            cipher.as_ref()
        ),
        "Shared imported sign-in must be reconnected by its owner"
    );
    let relay = RELAY
        .get_or_try_init(|| async {
            let listener =
                tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
            let relay = Arc::new(Relay {
                database: db.clone(),
                root: root.into(),
                address: format!("http://{}", listener.local_addr()?),
                client: reqwest::Client::builder()
                    .no_proxy()
                    .redirect(reqwest::redirect::Policy::none())
                    .timeout(Duration::from_secs(180))
                    .build()?,
                grants: Mutex::new(HashMap::new()),
                requests: Semaphore::new(4),
            });
            let app = Router::new()
                .route("/v1/chat/completions", post(forward))
                .route("/v1/messages", post(forward))
                .route("/v1/messages/count_tokens", post(forward))
                .layer(DefaultBodyLimit::max(LIMIT))
                .with_state(relay.clone());
            tokio::spawn(async move {
                let _ = axum::serve(listener, app).await;
            });
            Ok::<_, anyhow::Error>(relay)
        })
        .await?;
    let provider = choice
        .provider
        .ok_or_else(|| anyhow::anyhow!("Provider unavailable"))?;
    let model = choice
        .model
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("Model unavailable"))?;
    let mut grants = relay.grants.lock().await;
    grants.retain(|_, grant| grant.refreshed.elapsed() < LIFETIME);
    let token = grants
        .iter()
        .find(|(_, grant)| {
            grant.access.actor_user_id() == access.actor_user_id()
                && grant.provider == provider
                && &grant.model == model
                && grant.kind == choice.kind
        })
        .map(|(token, _)| *token)
        .unwrap_or_else(Uuid::new_v4);
    // Keep only the requesting account's current choice; an old agent cannot keep using it.
    grants.retain(|key, grant| {
        grant.access.actor_user_id() != access.actor_user_id() || *key == token
    });
    grants.insert(
        token,
        Grant {
            access: access.clone(),
            provider,
            model: model.clone(),
            kind: choice.kind,
            refreshed: Instant::now(),
        },
    );
    Ok(if choice.kind == "claude" {
        json!({"type":"claude_relay","token":token.to_string(),"address":relay.address})
    } else {
        json!({"type":"compatible","key":token.to_string(),"address":relay.address})
    })
}

fn failure() -> Response {
    (
        StatusCode::BAD_GATEWAY,
        "The shared model could not reply. Try again.",
    )
        .into_response()
}
async fn forward(
    State(relay): State<Arc<Relay>>,
    headers: HeaderMap,
    uri: Uri,
    bytes: Bytes,
) -> Response {
    let token = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .and_then(|v| v.parse::<Uuid>().ok());
    let Some(token) = token else {
        diag::fail(
            "chat-model",
            "call-refused",
            "the model call carried no valid token",
        );
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let Ok(body) = serde_json::from_slice::<Value>(&bytes) else {
        diag::fail(
            "chat-model",
            "call-refused",
            "the model call body was not JSON",
        );
        return StatusCode::BAD_REQUEST.into_response();
    };
    let mut grants = relay.grants.lock().await;
    let Some(grant) = grants.get_mut(&token) else {
        diag::fail("chat-model", "call-refused", "no live grant for this token");
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if let Err(status) = grant.authorize(&uri, &body) {
        diag::fail_with(
            "chat-model",
            "call-refused",
            if status == StatusCode::UNAUTHORIZED {
                "the grant expired"
            } else {
                "the call used a path, query or model the grant does not allow"
            },
            &[("status", status.as_str())],
        );
        return status.into_response();
    }
    let grant = grant.clone();
    drop(grants);
    let Ok(_permit) = relay.requests.try_acquire() else {
        diag::fail("chat-model", "call-refused", "too many model calls at once");
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    };
    diag::note("chat-model", "call-started", &[("kind", grant.kind)]);
    match request(&relay, &grant, uri.path(), body, &headers).await {
        Ok((content_type, output)) => {
            diag::note("chat-model", "call-finished", &[("kind", grant.kind)]);
            ([("content-type", content_type)], output).into_response()
        }
        Err(error) => {
            diag::fail_with(
                "chat-model",
                "call-failed",
                call_failure_reason(&error),
                &[("kind", grant.kind)],
            );
            failure()
        }
    }
}
/// A fixed phrase for why a model call failed. The error text itself is never logged.
fn call_failure_reason(error: &anyhow::Error) -> &'static str {
    if let Some(error) = error.downcast_ref::<reqwest::Error>() {
        return if error.is_timeout() {
            "the model service timed out"
        } else if error.is_connect() {
            "the model service could not be reached"
        } else {
            "the connection to the model service broke"
        };
    }
    match error.to_string().as_str() {
        "Chat choice unavailable" => "the chosen chat model could not be read",
        "Chat choice changed" => "the chat model changed during the turn",
        "Database unavailable" => "the database was unavailable",
        "Provider unavailable" => "the model provider is missing, inactive or not allowed",
        "Provider changed" => "the provider no longer matches the chosen model type",
        "Credential unavailable" => "the saved model sign-in could not be opened",
        "Endpoint unavailable" => "the model address is missing or not allowed",
        "Model unavailable" => "the model service refused the call",
        "Model reply too large" => "the model reply was too large",
        "Model reply refused" => "the model reply was refused",
        _ => "the model call failed",
    }
}
fn allowed_path(kind: &str, path: &str) -> bool {
    matches!(
        (kind, path),
        ("opencode", "/v1/chat/completions")
            | ("claude", "/v1/messages")
            | ("claude", "/v1/messages/count_tokens")
    )
}
async fn request(
    relay: &Relay,
    grant: &Grant,
    path: &str,
    body: Value,
    headers: &HeaderMap,
) -> anyhow::Result<(String, Vec<u8>)> {
    let access = &grant.access;
    let provider = grant.provider;
    let model = grant.model.as_str();
    let kind = grant.kind;
    let choice = crate::runner_config::read_choice(&relay.database, access, Some(&relay.root))
        .await
        .ok_or_else(|| anyhow::anyhow!("Chat choice unavailable"))?;
    anyhow::ensure!(
        choice.provider == Some(provider)
            && choice.model.as_deref() == Some(model)
            && choice.kind == kind,
        "Chat choice changed"
    );
    let cx = DataContext::open(&relay.database, access)
        .await
        .map_err(|_| anyhow::anyhow!("Database unavailable"))?;
    let row = cx.db().query_opt("SELECT p.encrypted_credential,p.base_url,p.auth_method,p.provider_kind::text FROM app.ai_provider_configs p WHERE p.id=$1 AND p.status='active' AND p.purpose='assistant' AND EXISTS (SELECT 1 FROM app.users actor WHERE actor.id=app.current_actor_user_id() AND actor.status='active') AND EXISTS (SELECT 1 FROM app.ai_configured_models m WHERE m.provider_config_id=p.id AND m.provider_model_id=$2 AND m.status='active' AND 'chat'=ANY(m.capabilities))", &[&provider, &model]).await?.ok_or_else(|| anyhow::anyhow!("Provider unavailable"))?;
    cx.commit()
        .await
        .map_err(|_| anyhow::anyhow!("Database unavailable"))?;
    let auth: String = row.get(2);
    let provider_kind: String = row.get(3);
    anyhow::ensure!(
        (kind == "claude" && provider_kind == "anthropic" && auth == "cli")
            || (kind == "opencode" && provider_kind == "openai-compatible"),
        "Provider changed"
    );
    let fields = crate::runner_credential::cipher(&relay.root)?
        .open(&row.get(0))
        .map_err(|_| anyhow::anyhow!("Credential unavailable"))?;
    let key = fields
        .get("apiKey")
        .ok_or_else(|| anyhow::anyhow!("Credential unavailable"))?;
    let base = match row.get::<_, Option<String>>(1) {
        Some(base) => base,
        None if kind == "claude" => "https://api.anthropic.com".into(),
        None => anyhow::bail!("Endpoint unavailable"),
    };
    let mut url = reqwest::Url::parse(&base)?;
    anyhow::ensure!(
        moss_module_host::ai::valid_endpoint_url(&base)
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none(),
        "Endpoint unavailable"
    );
    let prefix = url
        .path()
        .trim_end_matches('/')
        .trim_end_matches("/v1")
        .to_owned();
    url.set_path(&format!("{prefix}{path}"));
    if kind == "claude" {
        url.set_query(Some("beta=true"));
    }
    transmit(&relay.client, url, key, kind, body, headers).await
}
async fn transmit(
    client: &reqwest::Client,
    url: reqwest::Url,
    key: &Secret,
    kind: &str,
    body: Value,
    headers: &HeaderMap,
) -> anyhow::Result<(String, Vec<u8>)> {
    let mut authorization =
        reqwest::header::HeaderValue::from_str(&format!("Bearer {}", key.expose_secret()))?;
    authorization.set_sensitive(true);
    let mut request = client
        .post(url)
        .header("authorization", authorization)
        .header("content-type", "application/json")
        .body(serde_json::to_vec(&body)?);
    if kind == "opencode" {
        // OpenCode Go refuses inference without the agent's conversation id.
        request = request
            .header("x-opencode-session", session_id(headers))
            .header("user-agent", "moss");
    }
    if kind == "claude" {
        request = request.header("anthropic-version", "2023-06-01");
        let beta = headers
            .get("anthropic-beta")
            .and_then(|v| v.to_str().ok())
            .filter(|v| v.len() < 2048)
            .unwrap_or("oauth-2025-04-20");
        request = request.header(
            "anthropic-beta",
            if beta.contains("oauth-2025-04-20") {
                beta.to_owned()
            } else {
                format!("{beta},oauth-2025-04-20")
            },
        );
    }
    let mut response = request.send().await?;
    if !response.status().is_success() {
        diag::fail_with(
            "chat-model",
            "model-refused",
            "the model service answered with an error status",
            &[("status", response.status().as_str())],
        );
    }
    anyhow::ensure!(response.status().is_success(), "Model unavailable");
    let content_type = if response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/event-stream"))
    {
        "text/event-stream"
    } else {
        "application/json"
    }
    .to_owned();
    let mut output = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        anyhow::ensure!(output.len() + chunk.len() <= LIMIT, "Model reply too large");
        output.extend_from_slice(&chunk);
    }
    anyhow::ensure!(!echoes(&output, key.expose_secret()), "Model reply refused");
    // No upstream headers, remote errors, redirects or credential-bearing diagnostics escape.
    Ok((content_type, output))
}
/// The agent's own id keeps one conversation on one route. Only a plain token is passed on.
fn session_id(headers: &HeaderMap) -> String {
    ["x-opencode-session", "x-session-affinity"]
        .iter()
        .filter_map(|name| headers.get(*name)?.to_str().ok())
        .find(|v| {
            v.len() <= 128
                && v.starts_with("ses_")
                && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
        .map_or_else(|| format!("ses_{}", Uuid::new_v4().simple()), str::to_owned)
}
fn echoes(output: &[u8], key: &str) -> bool {
    if key.is_empty() {
        return false;
    }
    fn value_echoes(value: &Value, key: &str) -> bool {
        match value {
            Value::String(v) => v.contains(key),
            Value::Array(v) => v.iter().any(|v| value_echoes(v, key)),
            Value::Object(v) => v
                .iter()
                .any(|(k, v)| k.contains(key) || value_echoes(v, key)),
            _ => false,
        }
    }
    let text = String::from_utf8_lossy(output);
    text.contains(key)
        || serde_json::from_slice(output).is_ok_and(|v| value_echoes(&v, key))
        || text
            .lines()
            .filter_map(|v| v.strip_prefix("data: "))
            .filter_map(|v| serde_json::from_str(v).ok())
            .any(|v| value_echoes(&v, key))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_failed_model_call_is_logged_with_a_fixed_reason_never_the_error_text() {
        let marker = "SENTINEL-bearer-9d41";
        for error in [
            anyhow::anyhow!("upstream rejected Bearer {marker}"),
            anyhow::anyhow!("Model unavailable"),
            anyhow::anyhow!("Credential unavailable"),
        ] {
            assert!(!call_failure_reason(&error).contains(marker));
        }
        assert_eq!(
            call_failure_reason(&anyhow::anyhow!("upstream rejected Bearer {marker}")),
            "the model call failed"
        );
        assert_eq!(
            call_failure_reason(&anyhow::anyhow!("Model unavailable")),
            "the model service refused the call"
        );
    }
    #[test]
    fn allowed_model_calls_renew_idle_expiry_but_denied_calls_do_not() {
        let mut grant = Grant {
            access: AccessContext::new(Uuid::new_v4(), "idle-test"),
            provider: Uuid::new_v4(),
            model: "selected-model".into(),
            kind: "opencode",
            refreshed: Instant::now() - LIFETIME + Duration::from_secs(1),
        };
        let uri = "/v1/chat/completions".parse::<Uri>().unwrap();
        let before = grant.refreshed;
        assert_eq!(
            grant.authorize(&uri, &json!({"model":"wrong-model"})),
            Err(StatusCode::FORBIDDEN)
        );
        assert_eq!(grant.refreshed, before);
        grant
            .authorize(&uri, &json!({"model":"selected-model"}))
            .unwrap();
        assert!(grant.refreshed.elapsed() < Duration::from_secs(1));
        grant.refreshed = Instant::now() - LIFETIME;
        assert_eq!(
            grant.authorize(&uri, &json!({"model":"selected-model"})),
            Err(StatusCode::UNAUTHORIZED)
        );
    }
    #[tokio::test]
    async fn a_keyless_shared_provider_can_return_a_reply() {
        let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let url = format!(
            "http://{}/v1/chat/completions",
            listener.local_addr().unwrap()
        )
        .parse()
        .unwrap();
        let app = Router::new().route(
            "/v1/chat/completions",
            post(|| async { Json(json!({"reply":"keyless local reply"})) }),
        );
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let result = transmit(
            &reqwest::Client::new(),
            url,
            &Secret::new(""),
            "opencode",
            json!({"model":"selected-model"}),
            &HeaderMap::new(),
        )
        .await;
        server.abort();
        assert!(result.is_ok(), "keyless shared provider reply was refused");
        assert_eq!(
            serde_json::from_slice::<Value>(&result.unwrap().1).unwrap()["reply"],
            "keyless local reply"
        );
    }
    #[tokio::test]
    async fn codex_cannot_receive_a_relay_bearer() {
        let choice = crate::runner_config::Choice {
            kind: "codex",
            program_name: "codex",
            model: Some("selected-model".into()),
            provider: Some(Uuid::new_v4()),
            shared: true,
            ready: true,
        };
        let result = credential(
            &Database::unconnected("postgres://unused/moss", safety_core::db::RuntimeRole::App),
            Path::new("/must-not-open"),
            &AccessContext::new(Uuid::new_v4(), "relay-refusal"),
            &choice,
        )
        .await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn shared_model_replies_cannot_return_the_provider_credential() {
        let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let url = format!(
            "http://{}/v1/chat/completions",
            listener.local_addr().unwrap()
        )
        .parse()
        .unwrap();
        let app = Router::new().route(
            "/v1/chat/completions",
            post(|headers: HeaderMap| async move {
                assert_eq!(headers["authorization"], "Bearer synthetic-relay-upstream");
                assert!(!headers.contains_key("cookie"));
                Json(json!({"reply":"synthetic-relay-upstream"}))
            }),
        );
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let result = transmit(
            &reqwest::Client::new(),
            url,
            &Secret::new("synthetic-relay-upstream"),
            "opencode",
            json!({"model":"chosen-model"}),
            &HeaderMap::new(),
        )
        .await;
        server.abort();
        assert!(
            result.is_err(),
            "shared provider credential escaped into an agent reply"
        );
    }
    use axum::Json;
    #[test]
    fn relay_cannot_choose_other_provider_routes_or_hide_an_echo_in_json_or_sse() {
        assert!(allowed_path("claude", "/v1/messages"));
        assert!(!allowed_path("claude", "/v1/chat/completions"));
        assert!(!allowed_path("opencode", "/v1/files"));
        assert!(echoes(br#"{"text":"se\u0063ret"}"#, "secret"));
        assert!(echoes(b"data: {\"text\":\"se\\u0063ret\"}\n\n", "secret"));
    }
    #[tokio::test]
    async fn shared_chat_passes_on_the_agents_conversation_id() {
        // Replays OpenCode Go, which answers 400 MissingSessionID without the header.
        let app = Router::new().route(
            "/v1/chat/completions",
            post(|headers: HeaderMap| async move {
                match headers.get("x-opencode-session") {
                    Some(id) if headers.get("user-agent").is_some_and(|a| a == "moss") => {
                        (StatusCode::OK, id.to_str().unwrap().to_owned())
                    }
                    _ => (StatusCode::BAD_REQUEST, "MissingSessionID".into()),
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = reqwest::Url::parse(&format!(
            "http://{}/v1/chat/completions",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let key = Secret::new("provider-key");
        let send = |headers: HeaderMap| {
            let (url, key) = (url.clone(), &key);
            async move {
                let client = reqwest::Client::new();
                let (_, output) =
                    transmit(&client, url, key, "opencode", json!({}), &headers).await?;
                anyhow::Ok(String::from_utf8(output)?)
            }
        };
        let mut agent = HeaderMap::new();
        agent.insert("x-opencode-session", "ses_abc123".parse().unwrap());
        assert_eq!(send(agent.clone()).await.unwrap(), "ses_abc123");
        for bad in [
            "ses_bad value".to_owned(),
            format!("ses_{}", "a".repeat(200)),
        ] {
            agent.insert("x-opencode-session", bad.parse().unwrap());
            assert_ne!(send(agent.clone()).await.unwrap(), bad);
        }
        let mut other = HeaderMap::new();
        other.insert("x-session-affinity", "ses_affinity1".parse().unwrap());
        assert_eq!(send(other).await.unwrap(), "ses_affinity1");
        assert!(send(HeaderMap::new()).await.unwrap().starts_with("ses_"));
    }
    #[tokio::test]
    async fn relay_rejects_missing_expired_and_wrong_model_authorization_before_database_access() {
        let token = Uuid::new_v4();
        let mut grants = HashMap::new();
        grants.insert(
            token,
            Grant {
                access: AccessContext::new(Uuid::new_v4(), "relay-test"),
                provider: Uuid::new_v4(),
                model: "selected-model".into(),
                kind: "opencode",
                refreshed: Instant::now(),
            },
        );
        let relay = Arc::new(Relay {
            database: Database::unconnected(
                "postgres://unused/moss",
                safety_core::db::RuntimeRole::App,
            ),
            root: PathBuf::new(),
            address: String::new(),
            client: reqwest::Client::new(),
            grants: Mutex::new(grants),
            requests: Semaphore::new(1),
        });
        let body = Bytes::from_static(br#"{"model":"another-model"}"#);
        let uri = "/v1/chat/completions".parse::<Uri>().unwrap();
        let response = forward(
            State(relay.clone()),
            HeaderMap::new(),
            uri.clone(),
            body.clone(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let mut headers = HeaderMap::new();
        headers.insert("authorization", format!("Bearer {token}").parse().unwrap());
        let response = forward(
            State(relay.clone()),
            headers.clone(),
            uri.clone(),
            body.clone(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        relay.grants.lock().await.get_mut(&token).unwrap().refreshed = Instant::now() - LIFETIME;
        let response = forward(State(relay), headers, uri, body).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
}
