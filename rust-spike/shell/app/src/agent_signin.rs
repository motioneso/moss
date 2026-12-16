//! Owner-scoped login lifecycle. Only an allowlisted auth URL leaves the terminal; the minted
//! credential is sealed in the provider row. Legacy: settings/onboarding-routes.ts and
//! cli-runner/login-adapters.ts (`setup-token`), not the terminal-screen API.
use crate::agent_catalog::{self, Agent};
use crate::ai_settings::{failure, unavailable, Settings};
use axum::{
    body::Bytes,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Extension, Json, Router,
};
use moss_agents::terminal::{Terminal, TerminalSpec};
use safety_core::{access::AccessContext, db::DataContext, secret::Secret};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use uuid::Uuid;

struct Flow {
    owner: Uuid,
    agent: Agent,
    program: std::path::PathBuf,
    terminal: Terminal,
    output: String,
    url: Option<String>,
    code: Option<String>,
    closed: bool,
    submitted: bool,
    started: Instant,
    ready: bool,
    /// A sign-in link appeared at some point. Kept after the code is sent, unlike `url`.
    saw_url: bool,
}

/// Writes one sign-in step to the server log. Callers never pass a link, a code, a token or
/// the program's screen output; launcher lines come only through `launcher_lines`.
fn note(agent: &str, id: Option<Uuid>, step: impl std::fmt::Display) {
    match id {
        Some(id) => eprintln!("moss-server: agent sign-in {agent} {}: {step}", short(id)),
        None => eprintln!("moss-server: agent sign-in {agent}: {step}"),
    }
}

fn short(id: Uuid) -> String {
    id.simple().to_string()[..8].to_string()
}

/// The exit code `moss-confine` uses when it cannot confine or start the agent.
const LAUNCH_FAILED: u32 = 126;

/// The `moss-confine` launcher's own error lines, capped in length. They name a path and an
/// OS error. Only a launch that failed before the agent ran qualifies: nothing was typed in and
/// no link appeared, so the screen holds only the launcher's words.
fn launcher_lines(output: &str, code: Option<u32>, submitted: bool, saw_url: bool) -> Vec<&str> {
    if code != Some(LAUNCH_FAILED) || submitted || saw_url {
        return Vec::new();
    }
    output
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("moss-confine: could not ") && !l.contains("://"))
        .map(|l| l.get(..300).unwrap_or(l))
        .collect()
}

/// Reaps an ended program and logs how it ended.
async fn note_end(f: &mut Flow, id: Uuid) {
    let mut code = f.terminal.exit_code();
    for _ in 0..20 {
        if code.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        code = f.terminal.exit_code();
    }
    let shown = code.map_or_else(|| "unknown".to_string(), |c| c.to_string());
    let link = if f.saw_url { "yes" } else { "no" };
    note(
        &f.agent.id,
        Some(id),
        format!("program ended, exit code {shown}, sign-in link found: {link}"),
    );
    for line in launcher_lines(&f.output, code, f.submitted, f.saw_url) {
        note(&f.agent.id, Some(id), line);
    }
}

struct Service {
    settings: Arc<Settings>,
    flows: Mutex<HashMap<Uuid, Arc<tokio::sync::Mutex<Flow>>>>,
}
pub fn routes(settings: Arc<Settings>) -> Router {
    if let Some(root) = &settings.runner {
        // Sign-ins live only in memory, so any private login folder left by a stopped server
        // is stale.
        let _ = std::fs::remove_dir_all(root.join("codex-login"));
    }
    Router::new()
        .route("/api/onboarding/status", get(status))
        .route("/api/onboarding/provider-check", post(check))
        .route("/api/onboarding/provider-install", post(install))
        .route("/api/onboarding/provider-login/begin", post(begin))
        .route("/api/onboarding/provider-login/poll", post(poll))
        .route("/api/onboarding/provider-login/submit-token", post(submit))
        .route("/api/onboarding/provider-login/cancel", post(cancel))
        .with_state(Arc::new(Service {
            settings,
            flows: Mutex::default(),
        }))
}
async fn admin(service: &Service, access: &AccessContext) -> bool {
    let Ok(cx) = DataContext::open(&service.settings.database, access).await else {
        return false;
    };
    cx.db()
        .query_one("SELECT app.current_actor_is_admin()", &[])
        .await
        .is_ok_and(|r| r.get(0))
}
/// A subscription row counts as connected when it holds a usable credential. Codex keeps its
/// login in the server-owned shared file, not in the row.
fn connected_row(
    s: &Service,
    root: &std::path::Path,
    owner: Uuid,
    agent: Option<String>,
    stored: &Value,
) -> bool {
    if agent.as_deref() == Some("codex-acp") {
        return crate::codex_shared::canonical_usable(root, owner).is_some();
    }
    !crate::runner_credential::needs_sign_in("cli", stored, s.settings.cipher.as_deref())
}
async fn status(State(s): State<Arc<Service>>, Extension(a): Extension<AccessContext>) -> Response {
    let Some(root) = &s.settings.runner else {
        return Json(json!({"agents":[]})).into_response();
    };
    let Ok(cx) = DataContext::open(&s.settings.database, &a).await else {
        return unavailable();
    };
    let Ok(rows) = cx.db().query("SELECT acp_agent_id,encrypted_credential FROM app.ai_provider_configs WHERE owner_user_id=$1 AND auth_method='cli' AND status='active'", &[&a.actor_user_id()]).await else { return unavailable(); };
    let connected: Vec<Option<String>> = rows
        .iter()
        .filter(|r| connected_row(&s, root, a.actor_user_id(), r.get(0), &r.get(1)))
        .map(|r| r.get(0))
        .collect();
    let can_manage = cx
        .db()
        .query_one("SELECT app.current_actor_is_admin()", &[])
        .await
        .is_ok_and(|r| r.get::<_, bool>(0));
    let agents: Vec<Value> = agent_catalog::list(root).iter().map(|agent| {
        let installed = agent_catalog::program(root,agent).is_some();
        let ready = connected.iter().any(|id|id.as_deref()==Some(agent.id.as_str()));
        let available = root.join("available").join(&agent.program).is_file() || agent_catalog::recipe(agent).is_some();
        let can_sign_in = can_manage && installed && s.settings.cipher.is_some();
        json!({"id":agent.id,"name":agent.name,"state":if ready {"ready"} else if installed {"needs_login"} else {"not_installed"},"canManage":can_manage,"canInstall":available && can_manage,"canSignIn":can_sign_in,"canSignInAgain":ready && can_sign_in && agent.polls()})
    }).collect();
    Json(json!({"agents":agents})).into_response()
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Input {
    provider_kind: String,
    login_id: Option<Uuid>,
    token: Option<String>,
}
fn parse(body: &[u8]) -> Option<Input> {
    serde_json::from_slice(body).ok()
}
fn forbidden() -> Response {
    failure(
        StatusCode::FORBIDDEN,
        "Only an administrator can connect an agent.",
    )
}
async fn check(
    State(s): State<Arc<Service>>,
    Extension(a): Extension<AccessContext>,
    body: Bytes,
) -> Response {
    if !admin(&s, &a).await {
        return forbidden();
    }
    let Some(input) = parse(&body) else {
        return failure(StatusCode::BAD_REQUEST, "Choose an agent.");
    };
    let Some(root) = &s.settings.runner else {
        return unavailable();
    };
    let Some(agent) = agent_catalog::list(root)
        .into_iter()
        .find(|v| v.id == input.provider_kind)
    else {
        return failure(StatusCode::NOT_FOUND, "Agent unavailable.");
    };
    let Ok(cx) = DataContext::open(&s.settings.database, &a).await else {
        return unavailable();
    };
    let ready=cx.db().query_opt("SELECT encrypted_credential FROM app.ai_provider_configs WHERE owner_user_id=$1 AND acp_agent_id=$2 AND auth_method='cli' AND status='active' LIMIT 1",&[&a.actor_user_id(),&agent.id]).await.is_ok_and(|r|r.is_some_and(|r| connected_row(&s, root, a.actor_user_id(), Some(agent.id.clone()), &r.get(0))));
    Json(json!({"providerKind":agent.id,"installState":if ready {"ready"} else if agent_catalog::program(root,&agent).is_some(){"needs_login"} else {"not_installed"}})).into_response()
}
async fn install(
    State(s): State<Arc<Service>>,
    Extension(a): Extension<AccessContext>,
    body: Bytes,
) -> Response {
    if !admin(&s, &a).await {
        return forbidden();
    }
    let Some(input) = parse(&body) else {
        return failure(StatusCode::BAD_REQUEST, "Choose an agent.");
    };
    let Some(root) = &s.settings.runner else {
        return unavailable();
    };
    let Some(agent) = agent_catalog::list(root)
        .into_iter()
        .find(|v| v.id == input.provider_kind)
    else {
        return failure(StatusCode::NOT_FOUND, "Agent unavailable.");
    };
    if agent_catalog::install(root, &agent).await.is_err() {
        return failure(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The agent could not be installed. Check the connection and try again.",
        );
    }
    status(State(s), Extension(a)).await
}
async fn begin(
    State(s): State<Arc<Service>>,
    Extension(a): Extension<AccessContext>,
    body: Bytes,
) -> Response {
    if !admin(&s, &a).await {
        return forbidden();
    }
    if s.settings.cipher.is_none() {
        note("any", None, "refused, the credential key is unavailable");
        return unavailable();
    }
    let Some(input) = parse(&body) else {
        return failure(StatusCode::BAD_REQUEST, "Choose an agent.");
    };
    let Some(root) = &s.settings.runner else {
        note("any", None, "refused, no runner folder is set");
        return unavailable();
    };
    let Some(agent) = agent_catalog::list(root)
        .into_iter()
        .find(|v| v.id == input.provider_kind)
    else {
        note("unknown", None, "refused, unknown agent");
        return failure(StatusCode::NOT_FOUND, "Agent unavailable.");
    };
    let Some(program) = agent_catalog::program(root, &agent) else {
        note(
            &agent.id,
            None,
            format_args!("program {} not found, sign-in refused", agent.program),
        );
        return failure(StatusCode::UNPROCESSABLE_ENTITY, "Install the agent first.");
    };
    let id = Uuid::new_v4();
    note(
        &agent.id,
        Some(id),
        format_args!(
            "program found at {}, real folder {}",
            program.display(),
            moss_agents::confine::program_folder(&program)
                .map_or_else(|| "unresolved".to_string(), |d| d.display().to_string())
        ),
    );
    let mut extra = Vec::new();
    let home = if agent.polls() {
        // Legacy login-service.ts `start`: a working login short-circuits. This is a real
        // check, never a saved answer, so a person fixing a broken login always gets a fresh
        // place to sign in.
        if let Some(response) = short_circuit(&s, &a, root, &agent, &program, id).await {
            return response;
        }
        // The sign-in runs in its own private folder, so a failed or cancelled one can never
        // touch the working shared login. Only a checked sign-in is promoted.
        let dir = root.join("codex-login").join(id.to_string());
        let codex = dir.join(".codex");
        if crate::codex_login_io::Home::flow(root, id, true).is_err()
            || std::fs::write(
                codex.join("config.toml"),
                "check_for_update_on_startup = false\n",
            )
            .is_err()
        {
            note(
                &agent.id,
                Some(id),
                "could not make the private sign-in folder",
            );
            return unavailable();
        }
        extra.push((
            "CODEX_HOME".to_string(),
            codex.to_string_lossy().to_string(),
        ));
        dir
    } else {
        let home = root
            .join("accounts")
            .join(a.actor_user_id().to_string())
            .join("home");
        if crate::runner_config::make_private_dir(&home).is_err() {
            note(
                &agent.id,
                Some(id),
                "could not make the account's sign-in folder",
            );
            return unavailable();
        }
        home
    };
    let mut env = vec![
        ("HOME".into(), home.to_string_lossy().into()),
        ("TERM".into(), "dumb".into()),
        ("NO_COLOR".into(), "1".into()),
        ("BROWSER".into(), "true".into()),
        ("DISABLE_AUTOUPDATER".into(), "1".into()),
        ("TMPDIR".into(), home.to_string_lossy().into()),
    ];
    #[cfg(windows)]
    env.extend(moss_agents::runner::windows_environment(
        &home.to_string_lossy(),
        &home,
        &program,
    ));
    #[cfg(not(windows))]
    env.push(("PATH".into(), "/usr/local/bin:/usr/bin:/bin".into()));
    env.extend(extra);
    let terminal = match Terminal::spawn(&TerminalSpec {
        program: program.clone(),
        args: agent.login_args.clone(),
        cwd: home.clone(),
        env,
        confinement: login_confinement(&home, &program),
        rows: 24,
        cols: 120,
    }) {
        Ok(v) => v,
        Err(e) => {
            note(
                &agent.id,
                Some(id),
                format_args!("could not start the program: {e}"),
            );
            discard(root, id);
            return unavailable();
        }
    };
    note(
        &agent.id,
        Some(id),
        format_args!("started `{} {}`", agent.program, agent.login_args.join(" ")),
    );
    let polls = agent.polls();
    let agent_id = agent.id.clone();
    let flow = Arc::new(tokio::sync::Mutex::new(Flow {
        owner: a.actor_user_id(),
        agent,
        program,
        terminal,
        output: String::new(),
        url: None,
        code: None,
        closed: false,
        submitted: false,
        started: Instant::now(),
        ready: false,
        saw_url: false,
    }));
    {
        let mut flows = s.flows.lock().unwrap();
        // Bound login processes; expired sessions are removed by the timeout below.
        if flows.len() >= 8 {
            note(&agent_id, Some(id), "refused, eight sign-ins already open");
            if polls {
                discard(root, id);
            }
            return failure(
                StatusCode::TOO_MANY_REQUESTS,
                "Finish or cancel an open sign-in first.",
            );
        }
        flows.insert(id, flow.clone());
    }
    let service = Arc::downgrade(&s);
    let root = root.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(600)).await;
        if let Some(s) = service.upgrade() {
            s.flows.lock().unwrap().remove(&id);
        }
        if polls {
            discard(&root, id);
        }
    });
    advance(&s, &a, id, flow).await
}
fn find(
    s: &Service,
    a: &AccessContext,
    input: &Input,
) -> Option<(Uuid, Arc<tokio::sync::Mutex<Flow>>)> {
    let id = input.login_id?;
    let flow = s.flows.lock().unwrap().get(&id)?.clone();
    let _ = a;
    Some((id, flow))
}
async fn poll(
    State(s): State<Arc<Service>>,
    Extension(a): Extension<AccessContext>,
    body: Bytes,
) -> Response {
    if !admin(&s, &a).await {
        return forbidden();
    }
    let Some(input) = parse(&body) else {
        return unavailable();
    };
    let Some((id, flow)) = find(&s, &a, &input) else {
        return failure(StatusCode::NOT_FOUND, "Sign-in expired. Start again.");
    };
    {
        let f = flow.lock().await;
        if f.owner != a.actor_user_id() || f.agent.id != input.provider_kind {
            return failure(StatusCode::NOT_FOUND, "Sign-in unavailable.");
        }
    }
    advance(&s, &a, id, flow).await
}

/// Pause between the pasted code and the Enter that submits it.
const ENTER_DELAY: std::time::Duration = std::time::Duration::from_millis(400);

/// Types a code into the vendor screen as two writes, text then Enter as a carriage return.
/// The screen takes text and Enter that arrive together as one paste and waits, so a pause
/// separates them. `write` returns false when the terminal is gone.
async fn type_code<F, Fut>(code: &str, delay: std::time::Duration, mut write: F) -> bool
where
    F: FnMut(Vec<u8>) -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    if !write(code.as_bytes().to_vec()).await {
        return false;
    }
    tokio::time::sleep(delay).await;
    write(b"\r".to_vec()).await
}

async fn submit(
    State(s): State<Arc<Service>>,
    Extension(a): Extension<AccessContext>,
    body: Bytes,
) -> Response {
    if !admin(&s, &a).await {
        return forbidden();
    }
    let Some(mut input) = parse(&body) else {
        return unavailable();
    };
    let Some((id, flow)) = find(&s, &a, &input) else {
        return failure(StatusCode::NOT_FOUND, "Sign-in expired. Start again.");
    };
    let token = Secret::new(input.token.take().unwrap_or_default());
    if token.expose_secret().is_empty()
        || token.expose_secret().len() > 4096
        || token.expose_secret().chars().any(char::is_control)
    {
        return failure(
            StatusCode::BAD_REQUEST,
            "Paste the code from the sign-in page.",
        );
    }
    {
        let mut f = flow.lock().await;
        if f.owner != a.actor_user_id() || f.agent.id != input.provider_kind {
            return failure(StatusCode::NOT_FOUND, "Sign-in unavailable.");
        }
        if f.submitted || f.ready {
            return failure(
                StatusCode::CONFLICT,
                "The code was already sent. Check sign-in progress.",
            );
        }
        f.output.clear();
        f.url = None;
        f.submitted = true;
        note(
            &f.agent.id,
            Some(id),
            "code received, sending it to the program",
        );
    }
    let typed = type_code(token.expose_secret(), ENTER_DELAY, |bytes| {
        let flow = flow.clone();
        async move { flow.lock().await.terminal.write(&bytes).is_ok() }
    })
    .await;
    if !typed {
        note(
            &input.provider_kind,
            Some(id),
            "could not send the code, the program is gone",
        );
        return unavailable();
    }
    advance(&s, &a, id, flow).await
}
async fn cancel(
    State(s): State<Arc<Service>>,
    Extension(a): Extension<AccessContext>,
    body: Bytes,
) -> Response {
    let Some(input) = parse(&body) else {
        return unavailable();
    };
    let Some((id, flow)) = find(&s, &a, &input) else {
        return failure(StatusCode::NOT_FOUND, "Sign-in expired.");
    };
    let mut f = flow.lock().await;
    if f.owner != a.actor_user_id() || f.agent.id != input.provider_kind {
        return failure(StatusCode::NOT_FOUND, "Sign-in unavailable.");
    }
    note(&f.agent.id, Some(id), "cancelled");
    f.terminal.kill();
    s.flows.lock().unwrap().remove(&id);
    if let Some(root) = s.settings.runner.as_deref().filter(|_| f.agent.polls()) {
        discard(root, id);
    }
    Json(json!({"ok":true})).into_response()
}
async fn advance(
    s: &Service,
    a: &AccessContext,
    id: Uuid,
    flow: Arc<tokio::sync::Mutex<Flow>>,
) -> Response {
    let mut f = flow.lock().await;
    if f.owner != a.actor_user_id() {
        return failure(StatusCode::NOT_FOUND, "Sign-in unavailable.");
    }
    if f.started.elapsed() > Duration::from_secs(600) {
        note(&f.agent.id, Some(id), "expired after ten minutes");
        f.terminal.kill();
        s.flows.lock().unwrap().remove(&id);
        if let Some(root) = s.settings.runner.as_deref().filter(|_| f.agent.polls()) {
            discard(root, id);
        }
        return failure(StatusCode::GONE, "Sign-in expired. Start again.");
    }
    // Read for at most half a second. Polling does not hold a database transaction.
    let end = tokio::time::Instant::now() + Duration::from_millis(500);
    loop {
        match tokio::time::timeout_at(end, f.terminal.output.recv()).await {
            Ok(Some(bytes)) => {
                if f.output.len() + bytes.len() > 1024 * 1024 {
                    note(
                        &f.agent.id,
                        Some(id),
                        "stopped, the program printed over 1 MB",
                    );
                    f.terminal.kill();
                    return unavailable();
                }
                f.output.push_str(&String::from_utf8_lossy(&bytes));
            }
            Ok(None) => {
                f.closed = true;
                break;
            }
            Err(_) => break,
        }
    }
    if f.agent.polls() {
        return advance_device(s, a, id, &mut f).await;
    }
    if !f.submitted {
        let had = f.url.is_some();
        f.url = agent_catalog::authorization_url(&f.output, &f.agent);
        if !had && f.url.is_some() {
            f.saw_url = true;
            note(&f.agent.id, Some(id), "sign-in link found");
        }
    }
    let pattern = regex::Regex::new(r"(sk-ant-oat[A-Za-z0-9_-]{20,300})[\r\n\x1b\s]")
        .expect("fixed token pattern");
    if !f.ready {
        if let Some(token) = pattern
            .captures(&f.output)
            .map(|m| Secret::new(m[1].to_owned()))
        {
            f.terminal.kill();
            f.output.clear();
            f.url = None;
            note(&f.agent.id, Some(id), "token received, saving models");
            if save(s, a, &f.agent, token).await.is_err() {
                note(&f.agent.id, Some(id), "models could not be saved");
                s.flows.lock().unwrap().remove(&id);
                return failure(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Sign-in finished, but its models could not be saved. Start again.",
                );
            }
            f.ready = true;
            note(&f.agent.id, Some(id), "signed in");
        } else if f.closed {
            note_end(&mut f, id).await;
            s.flows.lock().unwrap().remove(&id);
            return failure(
                StatusCode::UNPROCESSABLE_ENTITY,
                if f.submitted {
                    "The sign-in ended without a login. Start again."
                } else {
                    "The sign-in program stopped before it gave a sign-in link. Start again."
                },
            );
        }
    }
    Json(json!({"providerKind":f.agent.id,"loginId":id,"status":if f.ready {"ready"} else if f.url.is_some(){"awaiting_token"} else {"awaiting_authorization"},"authorizationUrl":f.url,"installState":if f.ready {"ready"}else{"needs_login"}})).into_response()
}
/// Legacy `login-service.ts` `start`: a still-working login settles ready without opening a
/// flow. The shared login is checked with a real vendor request. A refused or unreachable
/// vendor opens the flow, because the person pressing sign in is asking to fix the login.
async fn short_circuit(
    s: &Service,
    a: &AccessContext,
    root: &std::path::Path,
    agent: &Agent,
    program: &std::path::Path,
    id: Uuid,
) -> Option<Response> {
    let owner = a.actor_user_id();
    // An owner's own existing login can become the shared one only through the signed,
    // one-time adoption in `codex_shared::sync`. The result is ignored when there is none.
    let _ = crate::codex_shared::sync(root, owner, owner).await;
    let login = crate::codex_shared::canonical_usable(root, owner)?;
    let crate::codex_login::Verdict::Accepted(models) =
        crate::codex_login::check(root, program, &login).await
    else {
        return None;
    };
    Some(match settle_codex(s, a, agent, models).await {
        Ok(()) => {
            note(
                &agent.id,
                Some(id),
                "existing sign-in still works, no new sign-in started",
            );
            device_reply(agent, id, true, None, None)
        }
        Err(_) => {
            note(
                &agent.id,
                Some(id),
                "existing sign-in works, but its models could not be saved",
            );
            failure(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Codex is signed in, but its models could not be saved. Try again.",
            )
        }
    })
}
fn device_reply(
    agent: &Agent,
    id: Uuid,
    ready: bool,
    url: Option<String>,
    code: Option<String>,
) -> Response {
    Json(json!({"providerKind":agent.id,"loginId":id,"mode":agent.mode,"status":if ready {"ready"} else {"awaiting_authorization"},"authorizationUrl":url,"userCode":code,"installState":if ready {"ready"} else {"needs_login"}})).into_response()
}
/// Removes a sign-in's private folder. Best effort; a stale folder is also swept at startup.
fn discard(root: &std::path::Path, id: Uuid) {
    let _ = std::fs::remove_dir_all(root.join("codex-login").join(id.to_string()));
}
/// Poll for the device sign-in. The login program polls its own backend and writes its login
/// file when the person approves. Legacy `deriveStatus`: a finished login is checked for real
/// before it is ready, and only then replaces the shared login (`onLoginReady`).
async fn advance_device(s: &Service, a: &AccessContext, id: Uuid, f: &mut Flow) -> Response {
    let Some(root) = s.settings.runner.as_deref() else {
        note(&f.agent.id, Some(id), "refused, no runner folder is set");
        return unavailable();
    };
    if !f.ready {
        let had = f.url.is_some();
        f.url = agent_catalog::authorization_url(&crate::codex_login::plain(&f.output), &f.agent);
        f.code = crate::codex_login::device_code(&f.output);
        if !had && f.url.is_some() {
            f.saw_url = true;
            note(&f.agent.id, Some(id), "sign-in link found");
        }
        if let Some((raw, login)) = crate::codex_shared::flow_login(root, id) {
            f.terminal.kill();
            f.output.clear();
            f.url = None;
            f.code = None;
            let failed = match crate::codex_login::check(root, &f.program, &login).await {
                crate::codex_login::Verdict::Accepted(models) => {
                    if crate::codex_shared::promote(root, a.actor_user_id(), &raw)
                        .await
                        .is_err()
                    {
                        Some("Codex signed in, but Moss could not share the sign-in. The previous sign-in is unchanged. Start again.")
                    } else if settle_codex(s, a, &f.agent, models).await.is_err() {
                        Some("Sign-in finished, but its models could not be saved. Start again.")
                    } else {
                        None
                    }
                }
                _ => Some("Codex signed in, but the sign-in could not be checked. The previous sign-in is unchanged. Start again."),
            };
            discard(root, id);
            if let Some(message) = failed {
                note(&f.agent.id, Some(id), message);
                s.flows.lock().unwrap().remove(&id);
                return failure(StatusCode::UNPROCESSABLE_ENTITY, message);
            }
            f.ready = true;
            note(&f.agent.id, Some(id), "signed in");
        } else if f.closed {
            note_end(f, id).await;
            f.terminal.kill();
            discard(root, id);
            s.flows.lock().unwrap().remove(&id);
            return failure(
                StatusCode::UNPROCESSABLE_ENTITY,
                "The sign-in ended without a login. The previous sign-in is unchanged. Start again.",
            );
        }
    }
    device_reply(&f.agent, id, f.ready, f.url.clone(), f.code.clone())
}
/// The saved row holds no secret for Codex: the shared login file is the credential. The
/// placeholder keeps the row shape the rest of the app expects.
async fn settle_codex(
    s: &Service,
    a: &AccessContext,
    agent: &Agent,
    models: Vec<String>,
) -> anyhow::Result<()> {
    let sealed = crate::ai_settings::seal_credential(
        s.settings
            .cipher
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Cipher unavailable"))?,
        Secret::new(""),
    );
    persist(s, a, agent, sealed, models).await
}
async fn save(s: &Service, a: &AccessContext, agent: &Agent, token: Secret) -> anyhow::Result<()> {
    let models = crate::ai_settings::discover(&agent.address, &token).await?;
    let sealed = crate::ai_settings::seal_credential(
        s.settings
            .cipher
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Cipher unavailable"))?,
        token,
    );
    persist(s, a, agent, sealed, models).await
}
async fn persist(
    s: &Service,
    a: &AccessContext,
    agent: &Agent,
    sealed: Value,
    models: Vec<String>,
) -> anyhow::Result<()> {
    let fresh = crate::runner_config::read_choice(&s.settings.database, a)
        .await
        .is_none();
    let cx = DataContext::open(&s.settings.database, a)
        .await
        .map_err(|_| anyhow::anyhow!("Database unavailable"))?;
    anyhow::ensure!(
        cx.db()
            .query_one("SELECT app.current_actor_is_admin()", &[])
            .await?
            .get::<_, bool>(0),
        "Administrator required"
    );
    let existing=cx.db().query_opt("SELECT id FROM app.ai_provider_configs WHERE owner_user_id=$1 AND acp_agent_id=$2 AND auth_method='cli' ORDER BY created_at LIMIT 1 FOR UPDATE",&[&a.actor_user_id(),&agent.id]).await?;
    let provider = existing
        .map(|r| r.get::<_, Uuid>(0))
        .unwrap_or_else(Uuid::new_v4);
    cx.db().execute("INSERT INTO app.ai_provider_configs(id,owner_user_id,provider_kind,display_name,base_url,encrypted_credential,auth_method,acp_agent_id) VALUES($1,$2,$3::text::app.ai_provider_kind,$4,$5,$6,'cli',$7) ON CONFLICT(id) DO UPDATE SET encrypted_credential=EXCLUDED.encrypted_credential,status='active',revoked_at=NULL,updated_at=now()",&[&provider,&a.actor_user_id(),&agent.provider_kind,&agent.name,&agent.address,&sealed,&agent.id]).await?;
    let mut candidates = Vec::new();
    for model in models {
        let tier = agent_catalog::model_tier(&model);
        let row=cx.db().query_one("INSERT INTO app.ai_configured_models(id,provider_config_id,owner_user_id,provider_model_id,display_name,capabilities,status,tier) VALUES($1,$2,$3,$4,$4,ARRAY['chat'],'disabled',$5) ON CONFLICT(owner_user_id,provider_config_id,provider_model_id) DO UPDATE SET display_name=EXCLUDED.display_name RETURNING id",&[&Uuid::new_v4(),&provider,&a.actor_user_id(),&model,&tier]).await?;
        candidates.push((
            match tier {
                "economy" => 0,
                "reasoning" => 2,
                _ => 1,
            },
            model,
            row.get::<_, Uuid>(0),
        ));
    }
    cx.commit()
        .await
        .map_err(|_| anyhow::anyhow!("Database unavailable"))?;
    if fresh {
        candidates.sort();
        if let Some((_, _, model)) = candidates.first() {
            // Run the same live checks and owner-authorized save as the model selector.
            // Failure leaves the connection available for an explicit model choice.
            let _ = crate::ai_settings::choose_default(
                State(s.settings.clone()),
                Extension(a.clone()),
                Bytes::from(json!({"modelId":model}).to_string()),
            )
            .await;
        }
    }
    Ok(())
}

fn login_confinement(
    home: &std::path::Path,
    program: &std::path::Path,
) -> Option<moss_agents::confine::Confinement> {
    #[cfg(target_os = "linux")]
    {
        use moss_agents::confine::{program_folder, Confinement, SYSTEM_READ, SYSTEM_WRITE};
        let launcher = std::env::current_exe().ok()?.parent()?.join("moss-confine");
        let mut read: Vec<_> = SYSTEM_READ.iter().map(std::path::PathBuf::from).collect();
        read.extend(program_folder(program));
        let mut write: Vec<_> = SYSTEM_WRITE
            .iter()
            .map(std::path::PathBuf::from)
            .filter(|p| p.exists())
            .collect();
        write.push(home.to_owned());
        Some(Confinement {
            read,
            write,
            launcher,
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (home, program);
        None
    }
}

#[cfg(test)]
mod keystroke_tests {
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    #[tokio::test]
    async fn the_code_and_enter_are_separate_writes_with_a_pause_between() {
        let log = Arc::new(Mutex::new(Vec::<(Vec<u8>, Instant)>::new()));
        let sink = log.clone();
        let delay = Duration::from_millis(60);

        let ok = super::type_code("abc#def", delay, |bytes| {
            let sink = sink.clone();
            async move {
                sink.lock().unwrap().push((bytes, Instant::now()));
                true
            }
        })
        .await;

        let log = log.lock().unwrap();
        assert!(ok);
        assert_eq!(log.len(), 2);
        assert_eq!(log[0].0, b"abc#def");
        assert_eq!(log[1].0, b"\r");
        assert!(log[1].1.duration_since(log[0].1) >= delay);
    }

    #[tokio::test]
    async fn a_failed_code_write_sends_no_enter() {
        let writes = Arc::new(Mutex::new(0));
        let count = writes.clone();

        let ok = super::type_code("abc", Duration::ZERO, |_| {
            *count.lock().unwrap() += 1;
            async { false }
        })
        .await;

        assert!(!ok);
        assert_eq!(*writes.lock().unwrap(), 1);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_sign_in_confinement_reads_a_linked_programs_real_folder() {
        let dir = std::env::temp_dir().join(format!("moss sign-in link {}", uuid::Uuid::new_v4()));
        let versions = dir.join("versions");
        let bin = dir.join("bin");
        std::fs::create_dir_all(&versions).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(versions.join("2.0.0"), "").unwrap();
        std::os::unix::fs::symlink(versions.join("2.0.0"), bin.join("claude")).unwrap();

        let c = super::login_confinement(&dir, &bin.join("claude")).unwrap();

        let real = std::fs::canonicalize(&versions).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(c.read.contains(&real), "{:?}", c.read);
    }

    const REFUSED: &str =
        "moss-confine: could not start /usr/local/bin/claude: Permission denied (os error 13)";

    #[test]
    fn a_failed_launch_logs_only_the_launchers_own_lines() {
        let output =
            format!("{REFUSED}\r\nmoss-confine: could not open https://x.test/a\r\nother\r\n");

        assert_eq!(
            super::launcher_lines(&output, Some(126), false, false),
            vec![REFUSED]
        );
    }

    #[test]
    fn nothing_from_the_screen_is_logged_once_the_agent_ran_or_a_code_was_typed() {
        let echoed = "moss-confine: could not pasted-code-123";

        assert!(super::launcher_lines(echoed, Some(126), true, false).is_empty());
        assert!(super::launcher_lines(echoed, Some(126), false, true).is_empty());
        assert!(super::launcher_lines(echoed, Some(1), false, false).is_empty());
        assert!(super::launcher_lines(echoed, None, false, false).is_empty());
    }
}
