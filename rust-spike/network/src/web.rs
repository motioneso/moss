use crate::{
    config::Config,
    firewall::Refusal,
    limit::SignInLimit,
    policy::{loopback, Policy},
    sharing::{Control, Failure},
};
use axum::{
    body::{to_bytes, Body},
    extract::{ConnectInfo, DefaultBodyLimit, Request, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    middleware::{self, Next},
    response::{Html, IntoResponse, Redirect, Response},
    routing::get,
    Extension, Json, Router,
};
use safety_core::{
    access::AccessContext,
    act_as::{InternalFrontDoorMark, ACT_AS_HEADER},
    auth, companion_gate,
    db::DataContext,
    device_requests::DeviceRequests,
    diag,
    error::ApiError,
    http::{log, Platform},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    net::SocketAddr,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    sync::{Mutex, Semaphore},
    time::timeout,
};

pub struct Network {
    pub platform: Arc<Platform>,
    pub policy: Policy,
    control: Option<Control>,
    config: Mutex<Config>,
    config_path: PathBuf,
    setup: Mutex<()>,
    limits: Mutex<SignInLimit>,
    hashing: Semaphore,
}

impl Network {
    /// Standalone module fixtures supply their own listener; the installed server uses
    /// `with_control` to coordinate its listener and operating-system firewall.
    pub fn new(
        platform: Arc<Platform>,
        config: Config,
        path: PathBuf,
    ) -> Result<Arc<Self>, String> {
        Self::with_control(platform, config, path, None)
    }

    pub fn with_control(
        platform: Arc<Platform>,
        config: Config,
        path: PathBuf,
        control: Option<Control>,
    ) -> Result<Arc<Self>, String> {
        Ok(Arc::new(Self {
            policy: config.policy()?,
            control,
            platform,
            config: Mutex::new(config),
            config_path: path,
            setup: Mutex::new(()),
            limits: Mutex::new(SignInLimit::default()),
            hashing: Semaphore::new(4),
        }))
    }
}

/// `private` includes the shell, modules and their fallback. All routes run inside one guard.
/// Signed-in handlers receive the actor as an Extension; no browser-provided actor is accepted.
pub fn router(network: Arc<Network>, private: Router, web: PathBuf) -> Router {
    let auth_routes = auth::routes().with_state(network.platform.clone());
    let pages = Router::new()
        .route("/sign-in", get(|| async { Html(include_str!("../assets/sign-in.html")) }))
        .route("/setup", get(|| async { Html(include_str!("../assets/setup.html")) }))
        .route("/sign-up", get(|| async { Html(include_str!("../assets/sign-up.html")) }))
        .route("/sharing.css", get(|| async { ([(header::CONTENT_TYPE, "text/css")], include_str!("../assets/sharing.css")) }))
        .route("/access.js", get(|| async { ([(header::CONTENT_TYPE, "text/javascript")], include_str!("../assets/access.js")) }))
        .route("/status.js", get(|| async { ([(header::CONTENT_TYPE, "text/javascript")], include_str!("../assets/status.js")) }))
        .route("/moss-start.js", get(|| async { ([(header::CONTENT_TYPE, "text/javascript")], "const app = await import('/app.js'); await app.default({module_or_path:'/app_bg.wasm'});") }))
        .route("/api/setup/status", get(setup_status))
        .route("/api/sign-up/status", get(sign_up_status))
        .route("/api/hello", get(|| async { Json(crate::instance::hello()) }))
        .route("/settings-pane/sharing", get(sharing_pane))
        .route("/api/network", get(network_status).put(set_sharing))
        .route("/api/network/legacy", axum::routing::delete(clear_legacy))
        .route("/api/network/logging", axum::routing::put(set_logging))
        .route("/api/network/certificate", get(public_certificate))
        .with_state(network.clone());
    // Static theme assets are public. The middleware's closed allowlist decides which ones.
    let assets = Router::new()
        .nest_service(
            "/fonts",
            tower_http::services::ServeDir::new(web.join("fonts")),
        )
        .route_service(
            "/app.css",
            tower_http::services::ServeFile::new(web.join("app.css")),
        )
        .route_service(
            "/boot-theme.js",
            tower_http::services::ServeFile::new(web.join("boot-theme.js")),
        )
        .route_service(
            "/icon.svg",
            tower_http::services::ServeFile::new(web.join("icon.svg")),
        )
        .route_service(
            CONTOURS,
            tower_http::services::ServeFile::new(web.join("textures/hero-contours.svg")),
        );
    private
        .merge(auth_routes)
        .merge(pages)
        .merge(assets)
        .layer(DefaultBodyLimit::max(2 * 1024 * 1024))
        .layer(middleware::from_fn_with_state(network, boundary))
}

/// The line art behind the green band, which the sign-in page also draws.
const CONTOURS: &str = "/textures/hero-contours.svg";

fn theme_asset(path: &str) -> bool {
    matches!(path, "/app.css" | "/boot-theme.js" | "/icon.svg" | CONTOURS)
        || path.starts_with("/fonts/")
}

/// Static files for sandboxed module screens. They hold no account data.
fn module_asset(path: &str) -> bool {
    path.starts_with("/module-ui/") || path.starts_with("/module-shared/")
}

fn public(path: &str) -> bool {
    (module_asset(path) && !path.starts_with("/module-ui/local."))
        || matches!(
            path,
            "/sign-in"
                | "/setup"
                | "/api/setup/status"
                | "/sign-up"
                | "/api/sign-up/status"
                | "/api/hello"
                | "/api/auth/sign-in/email"
                | "/api/auth/sign-up/email"
                | "/access.js"
                // A browser fetches its worker script with no way to sign in first.
                | "/service-worker.js"
                | "/app.css"
                | "/boot-theme.js"
                | "/icon.svg"
                | CONTOURS
        )
        || path.starts_with("/fonts/")
        || companion_gate::before_sign_in(path)
}

/// The only route a notifier device token opens. The token and `?client=<uuid>` identify the
/// device; only the token's SHA-256 is compared, inside the database.
const NOTIFIER_PATH: &str = "/api/notifier/notices";

async fn notifier_access(
    platform: &Platform,
    headers: &HeaderMap,
    query: Option<&str>,
) -> Result<AccessContext, ApiError> {
    let client = query
        .and_then(|q| q.split('&').find_map(|p| p.strip_prefix("client=")))
        .and_then(|v| uuid::Uuid::parse_str(v).ok())
        .ok_or(ApiError::Unauthorized)?;
    auth::resolve_notifier_access(platform, headers, client).await
}

fn denied(status: u16, code: &'static str) -> Response {
    (
        StatusCode::from_u16(status).unwrap_or(StatusCode::FORBIDDEN),
        Json(json!({"code":code})),
    )
        .into_response()
}

/// A refused sign-in session or device credential, with the fixed reason in the detailed log.
fn access_refused(error: ApiError, reason: &'static str) -> Response {
    let response = error.into_response();
    diag::fail_with(
        "network",
        "access-refused",
        reason,
        &[("status", &response.status().as_u16().to_string())],
    );
    response
}

/// A refusal that names, in the detailed log, which check refused and why.
fn refused(peer: SocketAddr, status: u16, code: &'static str, reason: &'static str) -> Response {
    diag::fail_with(
        "network",
        "request-refused",
        reason,
        &[
            ("code", code),
            ("status", &status.to_string()),
            (
                "peer",
                if loopback(peer.ip()) {
                    "this computer"
                } else {
                    "another device"
                },
            ),
        ],
    );
    denied(status, code)
}

async fn boundary(State(n): State<Arc<Network>>, mut request: Request, next: Next) -> Response {
    // The label is fixed; paths, queries, headers, bodies and response cookies are never logged.
    let cache = if theme_asset(request.uri().path()) {
        "private, max-age=3600"
    } else {
        "no-store"
    };
    let response = guarded(&n, &mut request, next).await;
    let mut response = response;
    // A checked module picture arrives with its own short private cache time; keep it.
    let kept = response.status().is_success()
        && response
            .headers()
            .get(header::CACHE_CONTROL)
            .is_some_and(|v| v.to_str().is_ok_and(|v| v.starts_with("private, max-age=")))
        && response
            .headers()
            .get(header::CONTENT_TYPE)
            .is_some_and(|v| v.to_str().is_ok_and(|v| v.starts_with("image/")));
    let cache = if response.status().is_success() {
        cache
    } else {
        "no-store"
    };
    if !kept {
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    }
    response
        .headers_mut()
        .insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    response.headers_mut().insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    // Module screens carry their own stricter policy from the module host.
    if !response.headers().contains_key("content-security-policy") {
        response.headers_mut().insert("content-security-policy", HeaderValue::from_static("default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; connect-src 'self'; img-src 'self' data:; font-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'"));
    }
    log(audit_line(response.status().as_u16()));
    response
}

pub fn audit_line(status: u16) -> Value {
    json!({"event":"https_request", "status":status})
}

async fn guarded(n: &Arc<Network>, request: &mut Request, next: Next) -> Response {
    let Some(ConnectInfo(peer)) = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .copied()
    else {
        diag::fail("network", "request-refused", "no peer address");
        return denied(403, "peer_required");
    };
    if request.uri().authority().is_some() || request.uri().scheme().is_some() {
        return refused(
            peer,
            421,
            "host_refused",
            "request target carried its own host",
        );
    }
    // Opaque module frames load their own public static files without credentials. Their
    // requests carry `Origin: null` and a cross-site fetch label, so only the host and
    // sharing checks apply to those read-only paths.
    let mut checked = request.headers().clone();
    if module_asset(request.uri().path()) && request.method() == Method::GET {
        checked.remove("origin");
        checked.remove("sec-fetch-site");
    }
    if let Err((status, reason)) =
        n.policy
            .check_why(&checked, request.method(), peer.ip(), request.uri().path())
    {
        return refused(
            peer,
            status,
            if status == 421 {
                "host_refused"
            } else {
                "origin_or_sharing_refused"
            },
            reason,
        );
    }
    let path = request.uri().path().to_owned();
    let signup = path == "/api/auth/sign-up/email";
    let signing_in = signup || path == "/api/auth/sign-in/email";
    let _permit = if signing_in {
        if !n.limits.lock().await.allow(peer.ip(), Instant::now()) {
            diag::fail(
                "network",
                "sign-in-refused",
                "too many tries from this address",
            );
            return limited();
        }
        // Bound body reads before taking scarce hashing slots or the owner-setup mutex.
        let body = std::mem::replace(request.body_mut(), Body::empty());
        let bytes = match timeout(Duration::from_secs(3), to_bytes(body, 16 * 1024)).await {
            Err(_) => {
                return refused(
                    peer,
                    408,
                    "sign_in_body_timeout",
                    "sign-in body was too slow",
                )
            }
            Ok(Err(_)) => {
                return refused(
                    peer,
                    413,
                    "sign_in_body_too_large",
                    "sign-in body was too large",
                )
            }
            Ok(Ok(bytes)) => bytes,
        };
        *request.body_mut() = Body::from(bytes);
        match n.hashing.try_acquire() {
            Ok(p) => Some(p),
            Err(_) => {
                diag::fail(
                    "network",
                    "sign-in-refused",
                    "all password-check slots busy",
                );
                return limited();
            }
        }
    } else {
        None
    };
    // Once an owner exists and an admin has opened sign-ups, anyone may sign up from any device;
    // the account waits for approval. Otherwise only first-owner setup on this computer passes.
    let open = if signup {
        match auth::sign_ups_open(&n.platform).await {
            Ok(open) => open,
            Err(e) => return e.into_response(),
        }
    } else {
        false
    };
    let _setup = if signup && !open {
        if !loopback(peer.ip()) || !n.policy.local_authority(request.headers()) {
            return refused(
                peer,
                403,
                "setup_is_local_only",
                "first-owner setup came from outside this computer",
            );
        }
        let guard = n.setup.lock().await;
        match owner_exists(&n.platform).await {
            Ok(false) => {}
            Ok(true) => return refused(peer, 403, "setup_is_complete", "owner already exists"),
            Err(e) => return e.into_response(),
        }
        Some(guard)
    } else {
        None
    };
    let mut scoped = None;
    let is_act_as = request.headers().contains_key(ACT_AS_HEADER);
    if is_act_as {
        if request
            .extensions()
            .get::<InternalFrontDoorMark>()
            .is_none()
        {
            return access_refused(
                ApiError::Unauthorized,
                "act-as grant rejected on external socket",
            );
        }
        if request.headers().contains_key(header::COOKIE)
            || request.headers().contains_key(header::AUTHORIZATION)
        {
            return access_refused(
                ApiError::Unauthorized,
                "act-as grant cannot combine with sign-in headers",
            );
        }
        let mut values = request.headers().get_all(ACT_AS_HEADER).iter();
        let Some(raw_header) = values.next() else {
            return access_refused(ApiError::Unauthorized, "missing act-as grant");
        };
        if values.next().is_some() {
            return access_refused(ApiError::Unauthorized, "duplicate act-as grant header");
        }
        let Ok(raw_token) = raw_header.to_str().map(str::to_owned) else {
            return access_refused(ApiError::Unauthorized, "malformed act-as grant header");
        };
        request.headers_mut().remove(ACT_AS_HEADER);
        request.headers_mut().remove(header::COOKIE);
        request.headers_mut().remove(header::AUTHORIZATION);
        let Ok(claim) = n
            .platform
            .act_as
            .consume(&raw_token, request.method(), &path)
        else {
            return access_refused(ApiError::Unauthorized, "act-as grant invalid or expired");
        };
        let req_id = format!("act-as:{}:{}", claim.thread_id, claim.turn_id);
        match auth::check_active_user(&n.platform, claim.actor_user_id, req_id).await {
            Ok(access) => {
                request.extensions_mut().insert(access);
            }
            Err(error) => return access_refused(error, "act-as actor account is not active"),
        }
    } else if path == NOTIFIER_PATH {
        // The notifier program holds a device token, not a session. The token opens only
        // this path.
        match notifier_access(&n.platform, request.headers(), request.uri().query()).await {
            Ok(access) => {
                request.extensions_mut().insert(access);
            }
            Err(error) => return access_refused(error, "device notice token not accepted"),
        }
    } else if let (false, Some((kind, token))) = (
        public(&path),
        companion_gate::companion_bearer(request.headers()),
    ) {
        // A device credential opens only its own short list of paths.
        match companion_gate::admit(
            &n.platform,
            request.headers(),
            request.method(),
            &path,
            kind,
            &token,
        )
        .await
        {
            Ok(admitted) => {
                scoped = Some(companion_gate::Scoped::new(
                    DeviceRequests::shared(),
                    admitted.access.request_id(),
                    admitted.device,
                ));
                request.extensions_mut().insert(admitted.access);
            }
            Err(error) => return access_refused(error, "device credential not accepted"),
        }
    } else if !public(&path) {
        match auth::resolve_access(&n.platform, request.headers()).await {
            Ok(access) => {
                request.extensions_mut().insert(access);
            }
            // A waiting account opening a page lands on sign-in, which says it is waiting.
            Err(
                ApiError::Unauthorized
                | ApiError::AccountState {
                    code: "account_pending_approval",
                    ..
                },
            ) if request.method() == Method::GET && !path.starts_with("/api/") => {
                return Redirect::to("/sign-in").into_response()
            }
            Err(error) => return access_refused(error, "no valid sign-in session"),
        }
    }
    let request = std::mem::replace(request, Request::new(Body::empty()));
    let mut response = next.run(request).await;
    if is_act_as {
        response.headers_mut().remove(header::SET_COOKIE);
    }
    drop(scoped);
    if !is_act_as && signing_in && response.status().is_success() {
        browser_auth_response(response).await
    } else {
        response
    }
}

fn limited() -> Response {
    let mut reply = denied(429, "sign_in_rate_limited");
    reply
        .headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
    reply
}

/// Whitelist the browser response. The underlying parity routes also serve nonbrowser clients
/// and return a token in JSON; this entrypoint delivers it exclusively in HttpOnly Set-Cookie.
pub async fn browser_auth_response(response: Response) -> Response {
    let (mut parts, body) = response.into_parts();
    let Ok(bytes) = to_bytes(body, 16 * 1024).await else {
        return denied(500, "invalid_auth_reply");
    };
    let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
        return denied(500, "invalid_auth_reply");
    };
    let Some(user) = value.get("user").and_then(Value::as_object) else {
        return denied(500, "invalid_auth_reply");
    };
    let user: serde_json::Map<String, Value> = [
        "id",
        "email",
        "name",
        "emailVerified",
        "image",
        "createdAt",
        "updatedAt",
        "isInstanceAdmin",
    ]
    .into_iter()
    .filter_map(|k| user.get(k).map(|v| (k.to_owned(), v.clone())))
    .collect();
    parts.headers.remove(header::CONTENT_LENGTH);
    Response::from_parts(
        parts,
        Body::from(json!({"user":user, "redirect":false}).to_string()),
    )
}

async fn owner_exists(platform: &Platform) -> Result<bool, ApiError> {
    let access = AccessContext::new(uuid::Uuid::nil(), "local-setup-status");
    let cx = DataContext::open(&platform.app, &access).await?;
    let row = cx
        .db()
        .query_one(
            "SELECT EXISTS (SELECT 1 FROM app.list_all_users() WHERE is_bootstrap_owner)",
            &[],
        )
        .await?;
    let exists = row.get(0);
    cx.commit().await?;
    Ok(exists)
}

async fn setup_status(
    State(n): State<Arc<Network>>,
    Extension(ConnectInfo(peer)): Extension<ConnectInfo<SocketAddr>>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    // A remote visitor learns no installation state.
    if !loopback(peer.ip()) || !n.policy.local_authority(&headers) {
        return Err(ApiError::http(403, "Set up Moss on this computer first"));
    }
    Ok(Json(json!({"complete":owner_exists(&n.platform).await?})))
}

/// Whether the sign-in page offers a sign-up. It tells a visitor only that sign-ups are open.
async fn sign_up_status(State(n): State<Arc<Network>>) -> Result<Json<Value>, ApiError> {
    Ok(Json(
        json!({"open":auth::sign_ups_open(&n.platform).await?}),
    ))
}

async fn require_admin(n: &Network, access: &AccessContext) -> Result<(), ApiError> {
    require_admin_to(n, access, "Only an administrator can change sharing").await
}

async fn require_admin_to(
    n: &Network,
    access: &AccessContext,
    refusal: &'static str,
) -> Result<(), ApiError> {
    let cx = DataContext::open(&n.platform.app, access).await?;
    let row = cx
        .db()
        .query_one(
            "SELECT is_instance_admin FROM app.get_user_by_id($1::uuid)",
            &[&access.actor_user_id()],
        )
        .await?;
    let admin: bool = row.get(0);
    cx.commit().await?;
    if !admin {
        return Err(ApiError::http(403, refusal));
    }
    Ok(())
}

/// The Sharing pane the Settings page loads. Members get the same refusal as the API.
async fn sharing_pane(
    State(n): State<Arc<Network>>,
    Extension(access): Extension<AccessContext>,
) -> Result<Html<&'static str>, ApiError> {
    require_admin(&n, &access).await?;
    Ok(Html(include_str!("../assets/sharing.html")))
}

async fn network_status(
    State(n): State<Arc<Network>>,
    Extension(access): Extension<AccessContext>,
) -> Result<Json<Value>, ApiError> {
    require_admin(&n, &access).await?;
    let config = n.config.lock().await;
    let bytes = tokio::fs::read(&config.certificate)
        .await
        .map_err(|_| ApiError::http(500, "Cannot read the public certificate"))?;
    let leaf = crate::instance::leaf_der(&bytes)
        .map_err(|_| ApiError::http(500, "Invalid public certificate"))?;
    let fingerprint = crate::instance::fingerprint(&leaf);
    // The address that opens this computer's own firewall settings, where the computer
    // has one. Linux has no single address for it, so the page explains instead.
    let firewall_settings = if cfg!(windows) {
        Some("ms-settings:windowsdefender")
    } else if cfg!(target_os = "macos") {
        Some("x-apple.systempreferences:com.apple.preference.security?Firewall")
    } else {
        None
    };
    Ok(Json(json!({
        "sharing":n.policy.sharing(),
        "origins":config.origins,
        "fingerprint":fingerprint,
        "firewall":n.control.as_ref().map(|c| c.firewall.state(c.port).word()),
        "firewall_settings":firewall_settings,
        "detailed_logging":diag::detailed(),
    })))
}

async fn public_certificate(
    State(n): State<Arc<Network>>,
    Extension(access): Extension<AccessContext>,
) -> Result<Response, ApiError> {
    require_admin(&n, &access).await?;
    let config = n.config.lock().await;
    let bytes = tokio::fs::read(&config.certificate)
        .await
        .map_err(|_| ApiError::http(500, "Cannot read the public certificate"))?;
    let leaf = crate::instance::leaf_der(&bytes)
        .map_err(|_| ApiError::http(500, "Invalid public certificate"))?;
    // Return only the parsed public leaf, even if an operator supplied a combined PEM file.
    Ok((
        [
            (header::CONTENT_TYPE, "application/pkix-cert"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=moss-certificate.cer",
            ),
        ],
        leaf,
    )
        .into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sharing {
    sharing: bool,
}

fn firewall_refused(refusal: Refusal, sharing: bool) -> Response {
    diag::fail_with(
        "network",
        "firewall-change-refused",
        refusal.word(),
        &[("sharing", if sharing { "on" } else { "off" })],
    );
    let message = match refusal {
        Refusal::Declined => "The firewall did not allow Moss.",
        Refusal::Unknown => "Could not confirm the firewall change. Try again.",
        Refusal::Failed | Refusal::Stuck => "The firewall did not take the change.",
        Refusal::Foreign => {
            "The firewall already has a rule with Moss's name that Moss did not create."
        }
        Refusal::NoManager => "Moss could not find a firewall manager it can use.",
        Refusal::Legacy => "An old Moss firewall rule is still there. Remove it by hand.",
        Refusal::ServiceUnavailable => "Reinstall Moss or restart the firewall.",
        Refusal::CleanedUp => "The old firewall rule was cleaned up. Try again to turn sharing on.",
    };
    (
        StatusCode::CONFLICT,
        Json(json!({"code":"app_firewall_refused", "reason":refusal.word(), "error":message, "sharing":sharing})),
    )
        .into_response()
}

/// Forgets a record from before ownership tokens, after the owner removed the old rule by
/// hand. This deletes no firewall rule.
async fn clear_legacy(
    State(n): State<Arc<Network>>,
    Extension(access): Extension<AccessContext>,
) -> Result<Response, ApiError> {
    require_admin(&n, &access).await?;
    let Some(control) = &n.control else {
        return Err(ApiError::http(500, "Sharing could not change. Try again."));
    };
    match control.firewall.clear_legacy() {
        Ok(()) => Ok(Json(
            json!({"sharing":false, "firewall":control.firewall.state(control.port).word()}),
        )
        .into_response()),
        Err(refusal) => Ok(firewall_refused(refusal, false)),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Logging {
    detailed: bool,
}

/// Turns detailed logging on or off. It takes effect at once and is kept across restarts.
async fn set_logging(
    State(n): State<Arc<Network>>,
    Extension(access): Extension<AccessContext>,
    Json(body): Json<Logging>,
) -> Result<Response, ApiError> {
    require_admin_to(&n, &access, "Only an administrator can change logging").await?;
    if !diag::set_detailed(body.detailed) {
        return Err(ApiError::http(
            500,
            "The logging choice was not saved, so it resets when Moss restarts. Try again.",
        ));
    }
    Ok(Json(json!({"detailed_logging":body.detailed})).into_response())
}

async fn note_sharing(n: &Network, access: &AccessContext, on: bool) {
    safety_core::server_log::note(
        &n.platform.app,
        access,
        safety_core::server_log::SHARING,
        safety_core::server_log::Target::Setting("sharing"),
        json!({ "on": on }),
    )
    .await;
}

async fn set_sharing(
    State(n): State<Arc<Network>>,
    Extension(access): Extension<AccessContext>,
    Json(body): Json<Sharing>,
) -> Result<Response, ApiError> {
    require_admin(&n, &access).await?;
    diag::note(
        "network",
        "sharing-change-requested",
        &[("on", if body.sharing { "yes" } else { "no" })],
    );
    let mut config = n.config.lock().await;
    let previous = config.sharing;
    let mut saved = config.clone();
    saved.sharing = body.sharing;
    let Some(control) = &n.control else {
        saved
            .write(&n.config_path)
            .map_err(|_| ApiError::http(500, "Sharing was not saved. Try again."))?;
        n.policy.set_sharing(saved.sharing);
        *config = saved;
        drop(config);
        note_sharing(&n, &access, body.sharing).await;
        return Ok(Json(json!({"sharing":body.sharing})).into_response());
    };
    let save = |on: bool| {
        let mut next = config.clone();
        next.sharing = on;
        next.write(&n.config_path).map_err(|_| ())
    };
    let result = control.apply(body.sharing, previous, &n.policy, save).await;
    let reply = |on: bool| {
        Json(json!({"sharing":on, "firewall":control.firewall.state(control.port).word()}))
            .into_response()
    };
    match result {
        Ok(()) => {
            *config = saved;
            drop(config);
            note_sharing(&n, &access, body.sharing).await;
            Ok(reply(body.sharing))
        }
        // Sharing is off either way; only the rule's removal was refused.
        Err(Failure::Firewall(refusal)) => {
            if !body.sharing {
                *config = saved;
            }
            Ok(firewall_refused(refusal, false))
        }
        Err(Failure::Save) => {
            diag::fail(
                "network",
                "sharing-change-failed",
                "could not save the sharing choice",
            );
            Err(ApiError::http(500, "Sharing was not saved. Try again."))
        }
        Err(Failure::Switch) => {
            diag::fail(
                "network",
                "sharing-change-failed",
                "could not switch the listener",
            );
            Err(ApiError::http(500, "Sharing could not change. Try again."))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use safety_core::act_as::{GrantClaim, DEFAULT_GRANT_TTL};
    use safety_core::auth::SessionCookies;
    use safety_core::db::{Database, RuntimeRole};
    use safety_core::origin::TrustedOrigins;
    use safety_core::secret::SecretCipher;
    use tower::ServiceExt;
    use uuid::Uuid;

    #[test]
    fn only_the_band_art_is_public_among_the_textures() {
        assert!(public("/textures/hero-contours.svg"));
        assert!(!public("/textures/"));
        assert!(!public("/textures/hero-contours.svg/../../index.html"));
        assert!(!public("/textures/other.svg"));
    }

    fn test_app() -> (Arc<Platform>, Router) {
        let pool = |role| Database::unconnected("postgres://nobody@127.0.0.1:1/none", role);
        let mut env = std::collections::HashMap::new();
        env.insert("NODE_ENV".to_owned(), "test".to_owned());
        let platform = Arc::new(Platform {
            app: pool(RuntimeRole::App),
            auth: pool(RuntimeRole::Auth),
            sessions: SessionCookies::from_env(&env).unwrap(),
            connectors: SecretCipher::connectors(&std::collections::HashMap::new()).unwrap(),
            origins: TrustedOrigins::from_env(&std::collections::HashMap::new(), 5199).unwrap(),
            act_as: Default::default(),
        });
        let config = Config {
            listen: "127.0.0.1:5199".parse().unwrap(),
            origins: vec!["https://localhost:5199".into()],
            sharing: false,
            redirect_plain_http: false,
            certificate: PathBuf::from("cert.pem"),
            private_key: PathBuf::from("key.pem"),
            credentials: PathBuf::from("creds.json"),
        };
        let network =
            Network::new(platform.clone(), config, PathBuf::from("network.json")).unwrap();
        let app = router(network, Router::new(), PathBuf::from("."));
        (platform, app)
    }

    #[tokio::test]
    async fn external_socket_and_cookie_mixed_act_as_grants_are_refused() {
        let (platform, app) = test_app();
        let token = platform.act_as.issue(
            GrantClaim {
                actor_user_id: Uuid::new_v4(),
                thread_id: Uuid::new_v4(),
                turn_id: "t1".into(),
                method: Method::GET,
                path: "/api/hello".into(),
            },
            DEFAULT_GRANT_TTL,
        );

        // 1. External connection (no InternalFrontDoorMark) presenting x-moss-act-as-grant -> 401.
        let mut ext_req = Request::builder()
            .method(Method::GET)
            .uri("/api/hello")
            .header(header::HOST, "localhost:5199")
            .header(ACT_AS_HEADER, token.as_str())
            .body(Body::empty())
            .unwrap();
        ext_req
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 40000))));
        let ext_resp = app.clone().oneshot(ext_req).await.unwrap();
        assert_eq!(ext_resp.status(), StatusCode::UNAUTHORIZED);

        // 2. Internal dispatch mixing Cookie + x-moss-act-as-grant -> 401.
        let mut mixed_req = Request::builder()
            .method(Method::GET)
            .uri("/api/hello")
            .header(header::HOST, "localhost:5199")
            .header(header::COOKIE, "session=abc")
            .header(ACT_AS_HEADER, token.as_str())
            .body(Body::empty())
            .unwrap();
        mixed_req
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 0))));
        mixed_req.extensions_mut().insert(InternalFrontDoorMark);
        let mixed_resp = app.oneshot(mixed_req).await.unwrap();
        assert_eq!(mixed_resp.status(), StatusCode::UNAUTHORIZED);
    }
}
