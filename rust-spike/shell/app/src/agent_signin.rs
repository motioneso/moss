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
    terminal: Terminal,
    output: String,
    url: Option<String>,
    submitted: bool,
    started: Instant,
    ready: bool,
}
struct Service {
    settings: Arc<Settings>,
    flows: Mutex<HashMap<Uuid, Arc<tokio::sync::Mutex<Flow>>>>,
}
pub fn routes(settings: Arc<Settings>) -> Router {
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
async fn status(State(s): State<Arc<Service>>, Extension(a): Extension<AccessContext>) -> Response {
    let Some(root) = &s.settings.runner else {
        return Json(json!({"agents":[]})).into_response();
    };
    let Ok(cx) = DataContext::open(&s.settings.database, &a).await else {
        return unavailable();
    };
    let Ok(rows) = cx.db().query("SELECT acp_agent_id,encrypted_credential FROM app.ai_provider_configs WHERE owner_user_id=$1 AND auth_method='cli' AND status='active'", &[&a.actor_user_id()]).await else { return unavailable(); };
    let connected: Vec<Option<String>> = rows.iter().filter(|r| !crate::runner_credential::needs_sign_in("cli", &r.get(1), s.settings.cipher.as_deref())).map(|r| r.get(0)).collect();
    let can_manage = cx
        .db()
        .query_one("SELECT app.current_actor_is_admin()", &[])
        .await
        .is_ok_and(|r| r.get::<_, bool>(0));
    let agents: Vec<Value> = agent_catalog::list(root).iter().map(|agent| {
        let installed = agent_catalog::program(root,agent).is_some();
        let ready = connected.iter().any(|id|id.as_deref()==Some(agent.id.as_str()));
        let available = root.join("available").join(&agent.program).is_file() || agent_catalog::recipe(agent).is_some();
        json!({"id":agent.id,"name":agent.name,"state":if ready {"ready"} else if installed {"needs_login"} else {"not_installed"},"canManage":can_manage,"canInstall":available && can_manage,"canSignIn":can_manage && installed && s.settings.cipher.is_some()})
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
    let ready=cx.db().query_opt("SELECT encrypted_credential FROM app.ai_provider_configs WHERE owner_user_id=$1 AND acp_agent_id=$2 AND auth_method='cli' AND status='active' LIMIT 1",&[&a.actor_user_id(),&agent.id]).await.is_ok_and(|r|r.is_some_and(|r| !crate::runner_credential::needs_sign_in("cli", &r.get(0), s.settings.cipher.as_deref())));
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
        return unavailable();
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
    let Some(program) = agent_catalog::program(root, &agent) else {
        return failure(StatusCode::UNPROCESSABLE_ENTITY, "Install the agent first.");
    };
    let home = root
        .join("accounts")
        .join(a.actor_user_id().to_string())
        .join("home");
    if crate::runner_config::make_private_dir(&home).is_err() {
        return unavailable();
    }
    let terminal = match Terminal::spawn(&TerminalSpec {
        program: program.clone(),
        args: agent.login_args.clone(),
        cwd: home.clone(),
        env: vec![
            ("HOME".into(), home.to_string_lossy().into()),
            ("PATH".into(), "/usr/local/bin:/usr/bin:/bin".into()),
            ("TERM".into(), "dumb".into()),
            ("NO_COLOR".into(), "1".into()),
            ("BROWSER".into(), "true".into()),
            ("DISABLE_AUTOUPDATER".into(), "1".into()),
            ("TMPDIR".into(), home.to_string_lossy().into()),
        ],
        confinement: login_confinement(&home, &program),
        rows: 24,
        cols: 120,
    }) {
        Ok(v) => v,
        Err(_) => return unavailable(),
    };
    let id = Uuid::new_v4();
    let flow = Arc::new(tokio::sync::Mutex::new(Flow {
        owner: a.actor_user_id(),
        agent,
        terminal,
        output: String::new(),
        url: None,
        submitted: false,
        started: Instant::now(),
        ready: false,
    }));
    {
        let mut flows = s.flows.lock().unwrap();
        // Bound login processes; expired sessions are removed by the timeout below.
        if flows.len() >= 8 {
            return failure(
                StatusCode::TOO_MANY_REQUESTS,
                "Finish or cancel an open sign-in first.",
            );
        }
        flows.insert(id, flow.clone());
    }
    let service = Arc::downgrade(&s);
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(600)).await;
        if let Some(s) = service.upgrade() {
            s.flows.lock().unwrap().remove(&id);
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
        if f.terminal
            .write(format!("{}\n", token.expose_secret()).as_bytes())
            .is_err()
        {
            return unavailable();
        }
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
    f.terminal.kill();
    s.flows.lock().unwrap().remove(&id);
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
        f.terminal.kill();
        return failure(StatusCode::GONE, "Sign-in expired. Start again.");
    }
    // Read for at most half a second. Polling does not hold a database transaction.
    let end = tokio::time::Instant::now() + Duration::from_millis(500);
    while let Ok(Some(bytes)) = tokio::time::timeout_at(end, f.terminal.output.recv()).await {
        if f.output.len() + bytes.len() > 1024 * 1024 {
            f.terminal.kill();
            return unavailable();
        }
        f.output.push_str(&String::from_utf8_lossy(&bytes));
    }
    if !f.submitted {
        f.url = agent_catalog::authorization_url(&f.output, &f.agent);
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
            if save(s, a, &f.agent, token).await.is_err() {
                s.flows.lock().unwrap().remove(&id);
                return failure(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Sign-in finished, but its models could not be saved. Start again.",
                );
            }
            f.ready = true;
        }
    }
    Json(json!({"providerKind":f.agent.id,"loginId":id,"status":if f.ready {"ready"} else if f.url.is_some(){"awaiting_token"} else {"awaiting_authorization"},"authorizationUrl":f.url,"installState":if f.ready {"ready"}else{"needs_login"}})).into_response()
}
async fn save(s: &Service, a: &AccessContext, agent: &Agent, token: Secret) -> anyhow::Result<()> {
    let models = crate::ai_settings::discover(&agent.address, &token).await?;
    let fresh = crate::runner_config::read_choice(&s.settings.database, a)
        .await
        .is_none();
    let sealed = crate::ai_settings::seal_credential(
        s.settings
            .cipher
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Cipher unavailable"))?,
        token,
    );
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
        use moss_agents::confine::{Confinement, SYSTEM_READ, SYSTEM_WRITE};
        let launcher = std::env::current_exe().ok()?.parent()?.join("moss-confine");
        let mut read: Vec<_> = SYSTEM_READ.iter().map(std::path::PathBuf::from).collect();
        if let Some(parent) = program.parent() {
            read.push(parent.to_owned());
        }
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
