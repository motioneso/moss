//! Google connect in the host. It builds the consent address, keeps the pending sign-in,
//! swaps the pasted code for tokens, seals the secrets and refreshes tokens near expiry.
//! The client secret and tokens stay here. Nothing in an answer to the package carries them.
use crate::store;
use anyhow::{anyhow, bail, ensure, Result};
use chrono::{DateTime, Utc};
use moss_module_host::network::{Network, Outbound, Response, Transport};
use moss_module_host::runtime::Request;
use portability::secrets::JsonSecretCipher;
use reqwest::{header::HeaderMap, Method};
use safety_core::{db::DataContext, diag};
use serde_json::{json, Map, Value};
use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use url::Url;
use uuid::Uuid;

pub const PROVIDER: &str = "google";
pub const AUTH_ENDPOINT: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub const TOKEN_ENDPOINT: &str = "https://oauth2.googleapis.com/token";
pub const GMAIL_BASE: &str = "https://gmail.googleapis.com/gmail/v1";
pub const CALENDAR_BASE: &str = "https://www.googleapis.com/calendar/v3";
pub const LOOPBACK_REDIRECT: &str = "http://localhost:1";
pub const CALENDAR_SCOPES: [&str; 1] = ["https://www.googleapis.com/auth/calendar"];
pub const SCOPES: [&str; 2] = [
    "https://www.googleapis.com/auth/gmail.modify",
    "https://www.googleapis.com/auth/calendar",
];
/// Tokens with more than this left are used as they are.
const FRESH_FOR: i64 = 60;
const HTTP_LIMIT: Duration = Duration::from_secs(10);
const COMPLETE_MAX: usize = 5;
const COMPLETE_WINDOW: Duration = Duration::from_secs(60);

/// Where token requests go and how. Production sends to Google over approved https only.
/// A test-only setting points it at a stand-in server.
pub struct GoogleConfig {
    transport: Arc<dyn Transport>,
    token_url: Url,
    hosts: BTreeSet<String>,
    allow_private: bool,
    gmail_base: Url,
    calendar_base: Url,
    api_hosts: BTreeSet<String>,
    retry_delay: Duration,
    now: Arc<dyn Fn() -> DateTime<Utc> + Send + Sync>,
    attempts: Mutex<HashMap<Uuid, VecDeque<Instant>>>,
}

impl GoogleConfig {
    pub fn production() -> Self {
        let url = Url::parse(TOKEN_ENDPOINT).expect("fixed address");
        Self::with_transport(Arc::new(Network), url, false)
    }

    /// Token requests to a stand-in Google on this machine, over plain http. This exists only
    /// for tests and the test-only setting, and it refuses any address that is not loopback.
    pub fn test_only_loopback(token_url: &str) -> Result<Self> {
        let url = Url::parse(token_url)
            .map_err(|_| anyhow!("The test-only Google address is not a URL"))?;
        let loopback = match url.host() {
            Some(url::Host::Domain(name)) => name == "localhost",
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            None => false,
        };
        ensure!(
            url.scheme() == "http" && loopback,
            "The test-only Google address must be http on this machine"
        );
        let mut config = Self::with_transport(Arc::new(PlainHttp), url.clone(), true);
        let origin = url.origin().ascii_serialization();
        config.gmail_base = Url::parse(&format!("{origin}/gmail/v1")).expect("loopback origin");
        config.calendar_base =
            Url::parse(&format!("{origin}/calendar/v3")).expect("loopback origin");
        config.api_hosts = url.host_str().map(String::from).into_iter().collect();
        Ok(config)
    }

    /// A transport that may reach any address, for a stand-in Google. Never used in a normal install.
    pub fn with_transport(
        transport: Arc<dyn Transport>,
        token_url: Url,
        allow_private: bool,
    ) -> Self {
        let hosts = token_url.host_str().map(String::from).into_iter().collect();
        Self {
            transport,
            token_url,
            hosts,
            allow_private,
            gmail_base: Url::parse(GMAIL_BASE).expect("fixed address"),
            calendar_base: Url::parse(CALENDAR_BASE).expect("fixed address"),
            api_hosts: ["gmail.googleapis.com", "www.googleapis.com"]
                .map(String::from)
                .into(),
            retry_delay: Duration::from_millis(250),
            now: Arc::new(Utc::now),
            attempts: Mutex::default(),
        }
    }

    pub(crate) fn gmail_base(&self) -> &Url {
        &self.gmail_base
    }

    pub(crate) fn calendar_base(&self) -> &Url {
        &self.calendar_base
    }

    pub(crate) fn retry_delay(&self) -> Duration {
        self.retry_delay
    }

    /// The wait before a retried Google read, times the attempt number. Tests shorten it.
    pub fn with_retry_delay(mut self, delay: Duration) -> Self {
        self.retry_delay = delay;
        self
    }

    pub(crate) fn now(&self) -> DateTime<Utc> {
        (self.now)()
    }

    /// A read from the Gmail or Calendar API. The outer error is a transport failure. The
    /// answer is the status and the body. Nothing here records the token or the body.
    pub(crate) async fn get(&self, url: Url, token: &str) -> Result<(u16, Vec<u8>)> {
        self.request(Method::GET, url, token, None, HTTP_LIMIT)
            .await
    }

    /// A write to the Gmail or Calendar API. It is sent once and never retried, because a
    /// repeated send would send twice. `limit` bounds the HTTP call itself, so the request
    /// cannot finish after the caller has already reported a failure.
    pub(crate) async fn request(
        &self,
        method: Method,
        url: Url,
        token: &str,
        body: Option<Value>,
        limit: Duration,
    ) -> Result<(u16, Vec<u8>)> {
        let transport = Arc::clone(&self.transport);
        let (hosts, allow_private) = (self.api_hosts.clone(), self.allow_private);
        let mut headers = HeaderMap::new();
        headers.insert(
            reqwest::header::AUTHORIZATION,
            format!("Bearer {token}")
                .parse()
                .map_err(|_| anyhow!("Unusable access token"))?,
        );
        let response = tokio::task::spawn_blocking(move || {
            transport.send(Outbound {
                url: &url,
                hosts: &hosts,
                allow_private,
                method,
                headers,
                body,
                timeout: limit.min(HTTP_LIMIT),
            })
        })
        .await
        .map_err(|_| anyhow!("The Google request did not finish"))??;
        Ok((response.status, response.body))
    }

    pub fn with_clock(mut self, now: Arc<dyn Fn() -> DateTime<Utc> + Send + Sync>) -> Self {
        self.now = now;
        self
    }

    /// At most five completions per person per minute, as on the old server.
    fn allow_complete(&self, actor: Uuid) -> bool {
        let mut all = self.attempts.lock().expect("limiter");
        let queue = all.entry(actor).or_default();
        let now = Instant::now();
        while queue
            .front()
            .is_some_and(|t| now.duration_since(*t) >= COMPLETE_WINDOW)
        {
            queue.pop_front();
        }
        if queue.len() >= COMPLETE_MAX {
            return false;
        }
        queue.push_back(now);
        true
    }
}

/// The answer to a refresh request that did not give a token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshFailure {
    NoConnection,
    /// Google refused the stored sign-in. The account now reads as needing sign-in.
    NeedsSignIn,
    /// The request itself failed. The stored sign-in is untouched.
    Unreachable,
}

pub async fn run(
    cx: &DataContext,
    cipher: &JsonSecretCipher,
    config: &GoogleConfig,
    request: &Request,
) -> Result<Value> {
    let p = &request.parameters;
    match (request.operation.as_str(), request.resource.as_str()) {
        ("set", "connectors.google-authorize") => {
            let result = authorize(cx, cipher, p).await;
            match &result {
                Ok(_) => diag::step("connector-signin", "google-authorize-started"),
                Err(_) => diag::fail(
                    "connector-signin",
                    "google-authorize-started",
                    "the sign-in could not be prepared",
                ),
            }
            result
        }
        ("set", "connectors.google-complete") => {
            let result = complete(cx, cipher, config, p).await;
            if let Err(_) = &result {
                diag::fail(
                    "connector-signin",
                    "google-complete",
                    "the sign-in failed before it finished",
                );
            }
            result
        }
        _ => bail!("Unknown connectors resource"),
    }
}

/// The consent address, with the same parameters in the same order as the old server.
pub fn build_auth_url(client_id: &str, state: &str) -> Url {
    build_auth_url_for_scopes(client_id, state, &SCOPES, true)
}

/// Builds a Google consent address for an explicit scope list. Personal-mode calendar-only
/// connections pass `CALENDAR_SCOPES` with `include_granted_scopes = false` so Google does not
/// silently attach earlier mail scopes when Gmail is already connected by app password.
pub fn build_auth_url_for_scopes(
    client_id: &str,
    state: &str,
    scopes: &[&str],
    include_granted_scopes: bool,
) -> Url {
    let mut url = Url::parse(AUTH_ENDPOINT).expect("fixed address");
    {
        let mut pairs = url.query_pairs_mut();
        pairs
            .append_pair("client_id", client_id)
            .append_pair("redirect_uri", LOOPBACK_REDIRECT)
            .append_pair("response_type", "code")
            .append_pair("access_type", "offline")
            .append_pair("prompt", "consent");
        if include_granted_scopes {
            pairs.append_pair("include_granted_scopes", "true");
        }
        pairs
            .append_pair("state", state)
            .append_pair("scope", &scopes.join(" "));
    }
    url
}

fn is_email_scope(scope: &str) -> bool {
    scope.contains("/auth/gmail.")
        || scope == "https://mail.google.com/"
        || scope == "gmail"
        || scope == "gmail.readonly"
        || scope.starts_with("email.")
}

fn is_sync_calendar_scope(scope: &str) -> bool {
    matches!(
        scope,
        "https://www.googleapis.com/auth/calendar"
            | "https://www.googleapis.com/auth/calendar.readonly"
            | "calendar"
            | "calendar.readonly"
    )
}

fn is_calendar_scope(scope: &str) -> bool {
    is_sync_calendar_scope(scope) || scope == "https://www.googleapis.com/auth/calendar.events"
}

async fn has_active_gmail_imap(cx: &DataContext) -> Result<bool> {
    let row = cx
        .db()
        .query_opt(
            "SELECT 1 FROM app.connector_accounts
              WHERE provider_id = 'imap-gmail' AND status = 'active'
              LIMIT 1",
            &[],
        )
        .await?;
    Ok(row.is_some())
}

fn extract_redirect_error(pasted: &str) -> Option<String> {
    let url = Url::parse(pasted.trim()).ok()?;
    url.query_pairs()
        .find(|(k, _)| k == "error")
        .map(|(_, v)| v.into_owned())
        .filter(|v| !v.is_empty())
}

/// Plain-English explanation when Google redirects back with `?error=...`.
/// Never echoes untrusted query values back into the response.
pub fn authorize_refusal_message(code: &str) -> &'static str {
    match code.trim().to_ascii_lowercase().as_str() {
        "client_user_mismatch" => {
            "This Personal Google app belongs to a different Google account. Sign in with the Google account that created the app, or create a new Personal app while signed in as this account."
        }
        "access_denied" => {
            "Google refused access. Make sure you approve the requested permissions and try again."
        }
        "org_internal" | "admin_policy_enforced" | "access_not_configured" => {
            "Your Google account or organization blocked this app. Check that the Google Calendar API is turned on for your project and that your account allows Personal apps."
        }
        "invalid_scope" => {
            "Google refused the requested permissions. Make sure the Google Calendar API is turned on in your Google project, then try again."
        }
        "unauthorized_client" | "invalid_client" => {
            "Google did not recognize this client. Check that you chose Desktop app and pasted the matching Client ID and Client secret."
        }
        _ => {
            "Google refused the sign-in. Check your Personal app settings in Google Cloud and try again."
        }
    }
}

/// Plain-English explanation when Google's token endpoint rejects the exchange.
/// Uses only allowlisted standard OAuth error codes, never raw response text.
pub fn token_refusal_message(code: Option<&str>) -> &'static str {
    match code {
        Some("invalid_client") => {
            "Google rejected the Client ID or Client secret. Check that both came from the same Desktop app client and try again."
        }
        Some("invalid_grant") => {
            "Google rejected the sign-in code because it expired or was already used. Open the consent screen again for a fresh code."
        }
        Some("unauthorized_client") => {
            "This Google client is not allowed to finish sign-in. Check that you chose Desktop app when creating your Personal app."
        }
        Some("access_denied") => {
            "Google refused access to this account. Try again from the consent screen."
        }
        Some("client_user_mismatch") => {
            "This Personal Google app belongs to a different Google account. Sign in with the Google account that created the app, or create a new Personal app while signed in as this account."
        }
        Some("invalid_scope") => {
            "Google refused the requested permissions. Make sure the Google Calendar API is turned on in your Google project, then try again."
        }
        Some("disabled_client") => {
            "This Google OAuth client is disabled. Create a new Personal app client and try again."
        }
        _ => {
            "Google refused the sign-in. Check the Client ID, Client secret, and that the Google Calendar API is turned on, then try again."
        }
    }
}

/// Pulls the code and state out of the pasted address. A failure here was a plain error in
/// the old server, so it answers 500 with the generic text.
pub fn parse_redirect(pasted: &str) -> Result<(String, String)> {
    let url =
        Url::parse(pasted.trim()).map_err(|_| anyhow!("Pasted redirect URL is not a valid URL"))?;
    let get = |name: &str| {
        url.query_pairs()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.into_owned())
            .filter(|v| !v.is_empty())
    };
    if let Some(error) = get("error") {
        bail!("Google returned an authorization error: {error}");
    }
    match (get("code"), get("state")) {
        (Some(code), Some(state)) => Ok((code, state)),
        _ => bail!("Redirect URL is missing the code or state parameter"),
    }
}

async fn authorize(cx: &DataContext, cipher: &JsonSecretCipher, p: &Value) -> Result<Value> {
    let client_id = store::text(p, "clientId")?;
    let client_secret = store::text(p, "clientSecret")?;
    let calendar_only = has_active_gmail_imap(cx).await?;
    let state = Uuid::new_v4().to_string();
    let sealed = store::seal(
        cipher,
        &json!({
            "clientId": client_id,
            "clientSecret": client_secret,
            "calendarOnly": calendar_only,
        }),
    )?;
    cx.db()
        .execute(
            "DELETE FROM app.connector_oauth_pending WHERE provider_id = $1",
            &[&PROVIDER],
        )
        .await?;
    cx.db()
        .execute(
            "INSERT INTO app.connector_oauth_pending
               (id, owner_user_id, provider_id, state, encrypted_secret, created_at)
             VALUES ($1, app.current_actor_user_id(), $2, $3, $4, now())",
            &[&Uuid::new_v4(), &PROVIDER, &state, &sealed],
        )
        .await?;
    let auth_url = if calendar_only {
        build_auth_url_for_scopes(client_id, &state, &CALENDAR_SCOPES, false)
    } else {
        build_auth_url(client_id, &state)
    };
    Ok(json!({"authUrl": auth_url.to_string()}))
}

fn failure(message: &str) -> Value {
    json!({"failure":message})
}

async fn complete(
    cx: &DataContext,
    cipher: &JsonSecretCipher,
    config: &GoogleConfig,
    p: &Value,
) -> Result<Value> {
    if !config.allow_complete(cx.actor_user_id()) {
        return Ok(json!({"refused":{"status":429,"body":{
            "statusCode":429,"error":"Too Many Requests",
            "message":"Rate limit exceeded, retry in 1 minute"}}}));
    }
    let redirect_url = store::text(p, "redirectUrl")?;
    if let Some(error_code) = extract_redirect_error(redirect_url) {
        diag::fail(
            "connector-signin",
            "google-complete",
            "Google refused the authorization",
        );
        return Ok(failure(authorize_refusal_message(&error_code)));
    }
    let (code, state) = parse_redirect(redirect_url).inspect_err(|_| {
        diag::fail(
            "connector-signin",
            "google-complete",
            "the pasted address was not usable",
        );
    })?;
    let pending = cx
        .db()
        .query_opt(
            "SELECT state, encrypted_secret FROM app.connector_oauth_pending WHERE provider_id = $1",
            &[&PROVIDER],
        )
        .await?;
    let Some(pending) = pending else {
        diag::fail(
            "connector-signin",
            "google-complete",
            "no sign-in was waiting",
        );
        return Ok(failure(
            "No pending Google authorization found \u{2014} start the connect flow again",
        ));
    };
    if pending.get::<_, String>(0) != state {
        diag::fail(
            "connector-signin",
            "google-complete",
            "the sign-in state did not match",
        );
        return Ok(failure(
            "Authorization state did not match \u{2014} please retry the connect flow",
        ));
    }
    let credentials = open(cipher, &pending.get::<_, Value>(1))?;
    let client_id = string(&credentials, "clientId")?;
    let client_secret = string(&credentials, "clientSecret")?;
    let calendar_only = credentials
        .get("calendarOnly")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || has_active_gmail_imap(cx).await?;
    let tokens = match post_token(
        config,
        &[
            ("code", code.as_str()),
            ("client_id", &client_id),
            ("client_secret", &client_secret),
            ("redirect_uri", LOOPBACK_REDIRECT),
            ("grant_type", "authorization_code"),
        ],
    )
    .await?
    {
        Ok(tokens) => tokens,
        Err(err) if matches!(err.status, 400 | 401 | 403) => {
            diag::fail_with(
                "connector-signin",
                "google-complete",
                "Google's token endpoint refused the code",
                &[("status", &err.status.to_string())],
            );
            return Ok(failure(token_refusal_message(err.code.as_deref())));
        }
        Err(err) => {
            diag::fail_with(
                "connector-signin",
                "google-complete",
                "Google's token endpoint refused the code",
                &[("status", &err.status.to_string())],
            );
            bail!("Google token endpoint returned {}", err.status);
        }
    };
    let Some(refresh) = tokens.refresh_token.filter(|s| !s.is_empty()) else {
        diag::fail(
            "connector-signin",
            "google-complete",
            "Google sent no refresh token",
        );
        return Ok(failure(
            "Google did not return a refresh token \u{2014} re-consent with prompt=consent",
        ));
    };
    let mut granted: Vec<String> = match &tokens.scope {
        Some(scope) if !scope.trim().is_empty() => {
            scope.split_whitespace().map(String::from).collect()
        }
        _ if calendar_only => CALENDAR_SCOPES.iter().map(|s| s.to_string()).collect(),
        _ => SCOPES.iter().map(|s| s.to_string()).collect(),
    };
    if calendar_only {
        granted.retain(|s| !is_email_scope(s));
        if !granted.iter().any(|s| is_sync_calendar_scope(s)) {
            diag::fail(
                "connector-signin",
                "google-complete",
                "Google did not grant calendar access",
            );
            return Ok(failure(
                "Google did not grant Google Calendar access. Open the consent screen again and approve Calendar access.",
            ));
        }
    } else if tokens
        .scope
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
        && !granted
            .iter()
            .any(|s| is_calendar_scope(s) || is_email_scope(s))
    {
        diag::fail(
            "connector-signin",
            "google-complete",
            "Google did not grant calendar or email access",
        );
        return Ok(failure(
            "Google did not grant Calendar or Gmail access. Open the consent screen again and approve access.",
        ));
    }
    let bundle = json!({
        "kind":"google-oauth","clientId":client_id,"clientSecret":client_secret,
        "accessToken":tokens.access_token,"refreshToken":refresh,
        "tokenExpiry":expiry(config, tokens.expires_in),"grantedScopes":granted,
    });
    let existing = cx
        .db()
        .query_opt(
            "SELECT id FROM app.connector_accounts WHERE provider_id = $1",
            &[&PROVIDER],
        )
        .await?;
    let account = match existing {
        Some(row) => {
            let id: Uuid = row.get(0);
            store::update(
                cx,
                cipher,
                &json!({"id":id.to_string(),"scopes":granted,"status":"active","tokenPayload":bundle}),
            )
            .await?
        }
        None => {
            store::create(
                cx,
                cipher,
                &json!({"providerId":PROVIDER,"scopes":granted,"status":"active","tokenPayload":bundle}),
            )
            .await?
        }
    };
    if let Some(account_id) = account["id"].as_str() {
        let key = moss_connectors::grants::key(account_id);
        let value = if calendar_only {
            json!({"email": false, "calendar": true})
        } else {
            let has_email = granted.iter().any(|s| is_email_scope(s));
            let has_calendar = granted.iter().any(|s| is_calendar_scope(s));
            json!({"email": has_email, "calendar": has_calendar})
        };
        cx.db()
            .execute(
                "INSERT INTO app.preferences(owner_user_id, key, value_json, updated_at)
                 VALUES (app.current_actor_user_id(), $1, $2, now())
                 ON CONFLICT (owner_user_id, key) DO UPDATE
                   SET value_json = EXCLUDED.value_json,
                       revision = app.preferences.revision + 1,
                       updated_at = EXCLUDED.updated_at",
                &[&key, &value],
            )
            .await?;
    }
    cx.db()
        .execute(
            "DELETE FROM app.connector_oauth_pending WHERE provider_id = $1",
            &[&PROVIDER],
        )
        .await?;
    diag::step("connector-signin", "google-complete");
    Ok(json!({"account":account}))
}

/// A token for the signed-in person's active Google account, refreshed when under a minute
/// is left or when `force` is set. Syncing uses this. It never reaches the package.
pub async fn fresh_access_token(
    cx: &DataContext,
    cipher: &JsonSecretCipher,
    config: &GoogleConfig,
    force: bool,
) -> Result<std::result::Result<String, RefreshFailure>> {
    Ok(fresh_access_token_traced(cx, cipher, config, force)
        .await?
        .0)
}

/// Same as `fresh_access_token`, and also says whether Google was asked. Callers that
/// waited behind a real refresh share its answer, including a failure.
pub async fn fresh_access_token_traced(
    cx: &DataContext,
    cipher: &JsonSecretCipher,
    config: &GoogleConfig,
    force: bool,
) -> Result<(std::result::Result<String, RefreshFailure>, bool)> {
    let row = cx
        .db()
        .query_opt(
            "SELECT id, encrypted_secret FROM app.connector_accounts
             WHERE provider_id = $1 AND status = 'active'",
            &[&PROVIDER],
        )
        .await?;
    let Some(row) = row else {
        return Ok((Err(RefreshFailure::NoConnection), false));
    };
    let id: Uuid = row.get(0);
    let original: Value = row.get(1);
    let mut bundle = open(cipher, &original)?;
    let left = DateTime::parse_from_rfc3339(&string(&bundle, "tokenExpiry")?)
        .map(|t| t.timestamp_millis() - (config.now)().timestamp_millis())
        .unwrap_or(0);
    if !force && left > FRESH_FOR * 1000 {
        return Ok((Ok(string(&bundle, "accessToken")?), false));
    }
    let refreshed = post_token(
        config,
        &[
            ("client_id", &string(&bundle, "clientId")?),
            ("client_secret", &string(&bundle, "clientSecret")?),
            ("refresh_token", &string(&bundle, "refreshToken")?),
            ("grant_type", "refresh_token"),
        ],
    )
    .await;
    // The person may have reconnected or disconnected while Google answered. Lock the row and
    // use that newer state instead of writing over it with a response to the old sign-in.
    let current = cx
        .db()
        .query_opt(
            "SELECT encrypted_secret FROM app.connector_accounts
             WHERE id = $1 AND status = 'active' FOR UPDATE",
            &[&id],
        )
        .await?;
    match current {
        None => return Ok((Err(RefreshFailure::NoConnection), true)),
        Some(row) if row.get::<_, Value>(0) != original => {
            let newer = open(cipher, &row.get::<_, Value>(0))?;
            return Ok((Ok(string(&newer, "accessToken")?), true));
        }
        Some(_) => {}
    }
    let tokens = match refreshed {
        Ok(Ok(tokens)) => tokens,
        Ok(Err(err)) if matches!(err.status, 400 | 401 | 403) => {
            diag::fail_with(
                "connector-signin",
                "google-token-refresh",
                "Google refused the saved sign-in",
                &[("status", &err.status.to_string())],
            );
            mark_needs_sign_in(cx, id).await?;
            return Ok((Err(RefreshFailure::NeedsSignIn), true));
        }
        _ => {
            diag::fail(
                "connector-signin",
                "google-token-refresh",
                "Google could not be reached or answered with an error",
            );
            return Ok((Err(RefreshFailure::Unreachable), true));
        }
    };
    bundle.insert("accessToken".into(), json!(tokens.access_token));
    bundle.insert(
        "tokenExpiry".into(),
        json!(expiry(config, tokens.expires_in)),
    );
    if let Some(next) = tokens.refresh_token.filter(|s| !s.is_empty()) {
        bundle.insert("refreshToken".into(), json!(next));
    }
    let token = tokens.access_token;
    store::update(
        cx,
        cipher,
        &json!({"id":id.to_string(),"tokenPayload":Value::Object(bundle)}),
    )
    .await?;
    Ok((Ok(token), true))
}

/// Records the same failed run with the same label the old sync wrote when sign-in failed.
async fn mark_needs_sign_in(cx: &DataContext, id: Uuid) -> Result<()> {
    let counts = json!({"calendarUpserted":0,"calendarReconciled":0,"emailUpserted":0,
        "emailFailures":0,"escalations":0,"truncated":false});
    cx.db()
        .execute(
            "UPDATE app.connector_accounts SET last_sync_finished_at = now(), updated_at = now(),
               last_sync_status = 'failed', last_sync_error = 'auth-error', last_sync_counts = $2
             WHERE id = $1",
            &[&id, &counts],
        )
        .await?;
    Ok(())
}

fn open(cipher: &JsonSecretCipher, envelope: &Value) -> Result<Map<String, Value>> {
    let parsed = cipher
        .parse_envelope(envelope)
        .map_err(|_| anyhow!("The stored Google sign-in cannot be read"))?;
    Ok(cipher
        .decrypt_json(&parsed)
        .map_err(|_| anyhow!("The stored Google sign-in cannot be read"))?
        .value)
}

fn string(map: &Map<String, Value>, name: &str) -> Result<String> {
    map.get(name)
        .and_then(Value::as_str)
        .map(String::from)
        .ok_or_else(|| anyhow!("The stored Google sign-in is incomplete"))
}

fn expiry(config: &GoogleConfig, seconds: i64) -> String {
    ((config.now)() + chrono::Duration::seconds(seconds))
        .format("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}

struct Tokens {
    access_token: String,
    expires_in: i64,
    refresh_token: Option<String>,
    scope: Option<String>,
}

struct TokenError {
    status: u16,
    code: Option<String>,
}

fn allowlisted_token_error(body: &[u8]) -> Option<String> {
    let value: Value = serde_json::from_slice(body).ok()?;
    let code = value["error"].as_str()?.trim().to_ascii_lowercase();
    match code.as_str() {
        "invalid_client"
        | "invalid_grant"
        | "unauthorized_client"
        | "access_denied"
        | "client_user_mismatch"
        | "invalid_scope"
        | "disabled_client" => Some(code),
        _ => None,
    }
}

/// Posts a token request off the async thread. The outer error is a transport failure,
/// the inner error is the status Google answered plus an allowlisted OAuth error code.
/// No raw body or secret goes into an error.
async fn post_token(
    config: &GoogleConfig,
    form: &[(&str, &str)],
) -> Result<std::result::Result<Tokens, TokenError>> {
    let body: Map<String, Value> = form
        .iter()
        .map(|(k, v)| (k.to_string(), json!(v)))
        .collect();
    let transport = Arc::clone(&config.transport);
    let (url, hosts, allow_private) = (
        config.token_url.clone(),
        config.hosts.clone(),
        config.allow_private,
    );
    let response = tokio::task::spawn_blocking(move || {
        let mut headers = HeaderMap::new();
        headers.insert(
            reqwest::header::CONTENT_TYPE,
            "application/x-www-form-urlencoded".parse().expect("header"),
        );
        transport.send(Outbound {
            url: &url,
            hosts: &hosts,
            allow_private,
            method: Method::POST,
            headers,
            body: Some(Value::Object(body)),
            timeout: HTTP_LIMIT,
        })
    })
    .await
    .map_err(|_| anyhow!("The Google request did not finish"))??;
    if !(200..300).contains(&response.status) {
        return Ok(Err(TokenError {
            status: response.status,
            code: allowlisted_token_error(&response.body),
        }));
    }
    let value: Value = serde_json::from_slice(&response.body)
        .map_err(|_| anyhow!("Google sent an unreadable token answer"))?;
    let access_token = value["access_token"].as_str().map(String::from);
    ensure!(access_token.is_some(), "Google sent no access token");
    Ok(Ok(Tokens {
        access_token: access_token.unwrap_or_default(),
        expires_in: value["expires_in"].as_i64().unwrap_or(3600),
        refresh_token: value["refresh_token"].as_str().map(String::from),
        scope: value["scope"].as_str().map(String::from),
    }))
}

/// Plain http to a local stand-in. Reached only through `GoogleConfig::test_only_loopback`.
struct PlainHttp;
impl Transport for PlainHttp {
    fn send(&self, r: Outbound<'_>) -> Result<Response> {
        let form = r
            .headers
            .get(reqwest::header::CONTENT_TYPE)
            .is_some_and(|h| h == "application/x-www-form-urlencoded");
        let mut request = reqwest::blocking::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(r.timeout)
            .build()?
            .request(r.method, r.url.clone())
            .headers(r.headers);
        if let Some(body) = &r.body {
            if form {
                let fields: Vec<(String, String)> = body
                    .as_object()
                    .into_iter()
                    .flatten()
                    .filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string())))
                    .collect();
                request = request.form(&fields);
            } else {
                request = request.json(body);
            }
        }
        let response = request
            .send()
            .map_err(|_| anyhow!("The remote service request failed"))?;
        let status = response.status().as_u16();
        Ok(Response {
            status,
            body: response.bytes()?.to_vec(),
        })
    }
}
