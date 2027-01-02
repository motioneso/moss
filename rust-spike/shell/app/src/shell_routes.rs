use super::*;

/// The UI shell's routes. `ShellData` is the seam: Phase 2/3 pass a database-backed
/// implementation here instead of the stub.
pub(super) fn router(data: Arc<Accounts>, web: PathBuf) -> Router {
    let attachments = data.attachments.clone();
    let platform = data.platform.clone();
    let index = web.join("index.html");
    let notifications_page = index.clone();
    let module_page = index.clone();
    let registry_page = index.clone();
    let local_page = index.clone();
    let ai_page = index.clone();
    let page = |index: PathBuf| get(move |uri: Uri| app_page(uri, index.clone()));
    let router = Router::new()
        .route("/notifications", get(move |uri: Uri| app_page(uri, notifications_page.clone())))
        .route("/briefing", page(index.clone()))
        .route("/agents", page(index.clone()))
        .route("/agents/space/{space}", page(index.clone()))
        .route("/agents/space/{space}/artifacts/{id}", page(index.clone()))
        .route("/api/agents/link", get(agents_routes::get_link).post(agents_routes::post_link))
        .route("/api/agents/events", get(agents_events_routes::get_events))
        .route("/api/agents/overview", get(agents_routes::get_overview))
        .route("/api/agents/spaces/{id}", axum::routing::put(agents_routes::put_space))
        .route("/api/agents/spaces/{id}/tasks", post(agents_task_routes::post_space_task))
        .route("/api/agents/chats/{key}", get(agents_chat_routes::get_chat))
        .route("/api/agents/chats/{key}/send", post(agents_chat_routes::post_send))
        .route("/api/agents/chats/{key}/stop", post(agents_change_routes::post_chat_stop))
        .route("/api/agents/tasks/{task_ref}/change", post(agents_change_routes::post_task_change))
        .route("/api/agents/spaces/{id}/autopilot", axum::routing::put(agents_change_routes::put_space_autopilot))
        .route(
            "/api/agents/tasks/{task_ref}",
            get(agents_task_routes::get_task).delete(agents_task_routes::delete_task),
        )
        .route("/api/agents/tasks/{task_ref}/accept", post(agents_chat_routes::post_accept))
        .route("/api/agents/tasks/{task_ref}/send-back", post(agents_task_routes::post_task_send_back))
        .route("/api/agents/tasks/{task_ref}/evidence", get(agents_artifact_routes::get_evidence))
        .route("/api/agents/artifacts/{id}", axum::routing::delete(agents_artifact_routes::delete_artifact))
        .route("/api/agents/artifacts/{id}/versions/{v}", get(agents_artifact_routes::get_artifact))
        .route("/api/agents/artifacts/{id}/versions/{v}/files/{name}", get(agents_artifact_routes::get_artifact_file))
        .route("/api/agents/artifacts/{id}/versions/{v}/reply", post(agents_artifact_routes::post_artifact_reply))
        .route("/api/agents/threads/{id}/messages", get(agents_routes::get_thread_messages))
        .route("/api/agents/asks", get(agents_asks_routes::get_asks))
        .route("/api/agents/asks/{id}/answer", post(agents_asks_routes::post_ask_answer))
        .route("/api/agents/import", get(agents_routes::get_import).post(agents_routes::post_import))
        .route("/api/agents/import/exports", get(agents_routes::get_import_exports))
        .route("/api/agents/import/pause", post(agents_routes::post_import_pause))
        .route("/api/agents/import/resume", post(agents_routes::post_import_resume))
        .route("/api/notifications", get(notifications::list))
        .route("/api/notifications/{id}/read", axum::routing::patch(notifications::mark_read))
        .route("/api/notifications/read-all", axum::routing::patch(notifications::mark_all))
        .route("/settings/ai", get(move |uri: Uri| app_page(uri, ai_page.clone())))
        .route("/settings/modules", get(move |uri: Uri| app_page(uri, module_page.clone())))
        .route("/settings/modules/registries", get(move |uri: Uri| app_page(uri, registry_page.clone())))
        .route("/settings/modules/local", get(move |uri: Uri| app_page(uri, local_page.clone())))
        // The Settings page. Export, Sharing, Backups and Updates were standalone pages here.
        .route("/settings", page(index.clone()))
        .route("/settings/profile", page(index.clone()))
        .route("/settings/appearance", page(index.clone()))
        .route("/settings/assistant", page(index.clone()))
        .route("/settings/alerts", page(index.clone()))
        .route("/settings/activity", page(index.clone()))
        .route("/settings/whatsnew", page(index.clone()))
        .route("/settings/log", page(index.clone()))
        .route("/settings/people", page(index.clone()))
        .route("/settings/devices", page(index.clone()))
        .route(
            "/api/me/assistant/told",
            get(|State(d): State<Arc<Accounts>>, Extension(access): Extension<AccessContext>| async move {
                // The same builder and tool list a chat turn uses, so the text shown is the text sent.
                let runner = d.runner_for(&access);
                let (modules, database) = (d.modules.clone(), d.platform.app.clone());
                let runtime = tokio::runtime::Handle::current();
                let told = tokio::task::spawn_blocking(move || {
                    let _entered = runtime.enter();
                    let tools = runner.and_then(|r| r.offered_tools().ok()).unwrap_or_default();
                    chat_instructions::told(modules, access, database, &tools)
                })
                .await
                .map_err(|_| safety_core::error::ApiError::Internal("standing instructions: build failed".into()))?;
                Ok::<_, safety_core::error::ApiError>(Json(serde_json::json!({ "told": told })))
            }),
        )
        .route("/settings/data", page(index.clone()))
        .route("/settings/export", page(index.clone()))
        .route("/settings/sharing", page(index.clone()))
        .route("/settings/backups", page(index.clone()))
        .route("/settings/updates", page(index.clone()))
        .route(
            "/api/shell",
            get(|State(d): State<Arc<Accounts>>, Extension(access): Extension<AccessContext>| async move {
                let cx = safety_core::db::DataContext::open(&d.platform.app, &access).await?;
                let row = cx.db().query_one("SELECT name, is_instance_admin FROM app.get_user_by_id($1::uuid)", &[&access.actor_user_id()]).await?;
                let mut shell = d.for_actor(&access).shell();
                shell.account.display_name = row.get(0);
                shell.account.is_admin = row.get(1);
                let persona: Option<serde_json::Value> = cx
                    .db()
                    .query_opt(
                        "SELECT value_json FROM app.preferences WHERE owner_user_id = $1::uuid AND key = $2",
                        &[&access.actor_user_id(), &chat_instructions::PERSONA_KEY],
                    )
                    .await?
                    .map(|r| r.get(0));
                if let Some(name) = chat_instructions::saved_assistant_name(persona.as_ref()) {
                    shell.assistant_name = name;
                }
                let locale: Option<serde_json::Value> = cx
                    .db()
                    .query_opt(
                        "SELECT value_json FROM app.preferences WHERE owner_user_id = $1::uuid AND key = $2",
                        &[&access.actor_user_id(), &profile_settings::LOCALE_KEY],
                    )
                    .await?
                    .map(|r| r.get(0));
                shell.account.twelve_hour_clock = profile_settings::twelve_hour_clock(locale.as_ref());
                shell.account.owner_id = access.actor_user_id().to_string();
                // The account, name and admin flag are real here. The sample label and the
                // made-up unread count belong to the stub only.
                shell.sample_data = false;
                shell.account.unread_notifications = notifications::unread(&cx).await?;
                shell.chat_unread = 0;
                shell.nav[0].links.push(moss_shell_contract::NavLink {
                    path: "/notifications".into(), label: "Notifications".into(), icon: "bell".into(), unread: 0,
                });
                // Settings opens from the account menu only, not the sidebar.
                let running = moss_shell_contract::settings::Running { modules: d.can_install_modules, jobs: HOST_JOBS.get().is_some() };
                shell.settings = moss_shell_contract::settings::settings_groups(shell.account.is_admin, running);
                let is_owner = cx
                    .db()
                    .query_opt("SELECT is_bootstrap_owner FROM app.users WHERE id=$1::uuid", &[&access.actor_user_id()])
                    .await
                    .ok()
                    .flatten()
                    .is_some_and(|r| r.get::<_, bool>(0));
                cx.commit().await?;
                // After the commit: the module reads open their own database connections.
                if running.modules {
                    shell.settings = moss_shell_contract::settings::settings_groups_with(
                        shell.account.is_admin,
                        running,
                        module_settings_panes(d.modules.clone(), access.clone(), shell.account.is_admin).await,
                    );
                }
                if let Some(queue) = HOST_JOBS.get() {
                    let _ = moss_host_jobs::ensure_schedules(queue, access.actor_user_id()).await;
                    proactive_scan::reconcile(&d.platform.app, queue, access.actor_user_id()).await;
                    digest_mail::reconcile(&d.platform.app, queue, access.actor_user_id()).await;
                    if is_owner {
                        let _ = moss_host_jobs::upgrade_jobs::ensure_upgrade_schedule(queue, access.actor_user_id()).await;
                        let _ = moss_host_jobs::ensure_heartbeat_sweep_schedule(queue, access.actor_user_id()).await;
                    }
                }
                if let Some(admin) = &d.module_admin {
                    module_refresh::app_open(admin.clone(), d.modules.clone());
                }
                Ok::<_, safety_core::error::ApiError>(Json::<ShellView>(shell))
            }),
        )
        .route("/api/companion/protocol", post(companion::protocol))
        .route("/api/companion/pair", post(companion::pair))
        .route("/api/companion/pair/attempt", post(companion::attempt))
        .route("/api/companion/pair/decide", post(companion::decide))
        .route("/api/companion/pair/redeem", post(companion::redeem))
        .route("/api/companion/pair/cancel", post(companion::cancel))
        // The Meetings Devices screen reaches these through its own module path.
        .route("/api/m/meetings/devices", get(companion_owner::list))
        .route(
            "/api/m/meetings/devices/{id}",
            axum::routing::patch(companion_owner::rename).delete(companion_owner::unlink),
        )
        .route("/api/m/meetings/link/attempt", post(companion::attempt))
        .route("/api/m/meetings/link/decide", post(companion::decide))
        .route("/service-worker.js", get(service_worker))
        .route("/api/notifications/push/test", post(push::send_test))
        .route("/api/companion/heartbeat", post(companion::heartbeat))
        .route("/api/companion/device", axum::routing::patch(companion::rename))
        .route("/api/companion/logout", post(companion::logout))
        .route("/api/companion/ring-session", get(companion::ring_session))
        .route("/api/companion/ring-logout", post(companion::ring_logout))
        .route("/api/desktop/notices", get(desktop_notices::list).post(desktop_notices::accept))
        // The notifier program signs in with a device token instead of a session.
        .route("/api/notifier/notices", get(desktop_notices::list).post(desktop_notices::accept))
        .route(
            "/api/desktop/notifier",
            post(desktop_notices::register_notifier).delete(desktop_notices::remove_notifier),
        )
        .route(
            "/api/chat/thread",
            get(|State(d): State<Arc<Accounts>>, Extension(access): Extension<AccessContext>| async move { Json::<ChatThread>(d.for_actor(&access).chat_thread()) }),
        )
        .route(
            "/api/chat/threads",
            get(|State(d): State<Arc<Accounts>>, Extension(access): Extension<AccessContext>| async move {
                match d.for_actor(&access).chat_threads() {
                    Ok(threads) => Json(threads).into_response(),
                    Err(error) => chat_error(error),
                }
            })
            .post(|State(d): State<Arc<Accounts>>, Extension(access): Extension<AccessContext>| async move {
                match d.for_actor(&access).new_side_chat() {
                    Ok(thread) => Json::<ChatThread>(thread).into_response(),
                    Err(error) => chat_error(error),
                }
            }),
        )
        .route(
            "/api/chat/threads/{id}/select",
            post(|State(d): State<Arc<Accounts>>, Extension(access): Extension<AccessContext>, axum::extract::Path(id): axum::extract::Path<String>| async move {
                match d.for_actor(&access).select_chat_thread(&id) {
                    Ok(thread) => Json::<ChatThread>(thread).into_response(),
                    Err(error) => chat_error(error),
                }
            }),
        )
        .route(
            "/api/chat/messages",
            post(
                |State(d): State<Arc<Accounts>>, Extension(access): Extension<AccessContext>, Json(body): Json<SendMessage>| async move {
                    // The turn runs in the background. The drawer polls the thread for its progress.
                    if !body.attachment_ids.is_empty() && d.runner.is_none() {
                        return (StatusCode::SERVICE_UNAVAILABLE, Json(serde_json::json!({"error":"Connect an AI before sending attachments."}))).into_response();
                    }
                    let data = d.for_actor(&access);
                    // The saved AI choice reaches the runner before each message, so a change
                    // takes effect without a restart.
                    if let Some(runner) = &d.runner {
                        if !runner_config::sync(&d.platform.app, runner, &access).await {
                            let message = runner_config::failure_message(&d.platform.app, runner, &access).await;
                            return (StatusCode::SERVICE_UNAVAILABLE, Json(serde_json::json!({"error":message}))).into_response();
                        }
                    }
                    match data.send_message(&body) {
                        Ok(thread) => (StatusCode::ACCEPTED, Json::<ChatThread>(thread)).into_response(),
                        Err(error) => chat_error(error),
                    }
                },
            ),
        )
        .route(
            "/api/chat/stop",
            post(
                |State(d): State<Arc<Accounts>>, Extension(access): Extension<AccessContext>| async move {
                    let actor = access.actor_user_id().to_string();
                    match d.for_actor(&access).stop_chat_turn(&actor) {
                        Ok(thread) => Json::<ChatThread>(thread).into_response(),
                        Err(error) => chat_error(error),
                    }
                },
            ),
        )
        .route(
            "/api/chat/job/keep-going",
            post(
                |State(d): State<Arc<Accounts>>, Extension(access): Extension<AccessContext>| async move {
                    let actor = access.actor_user_id().to_string();
                    match d.for_actor(&access).keep_going_job(&actor) {
                        Ok(thread) => Json::<ChatThread>(thread).into_response(),
                        Err(error) => chat_error(error),
                    }
                },
            ),
        )
        .route(
            "/api/chat/queue",
            post(
                |State(d): State<Arc<Accounts>>, Extension(access): Extension<AccessContext>, Json(body): Json<SendMessage>| async move {
                    let data = d.for_actor(&access);
                    if let Some(runner) = &d.runner {
                        if !runner_config::sync(&d.platform.app, runner, &access).await {
                            let message = runner_config::failure_message(&d.platform.app, runner, &access).await;
                            return (StatusCode::SERVICE_UNAVAILABLE, Json(serde_json::json!({"error":message}))).into_response();
                        }
                    }
                    match data.queue_message(&body) {
                        Ok(thread) => (StatusCode::ACCEPTED, Json::<ChatThread>(thread)).into_response(),
                        Err(error) => chat_error(error),
                    }
                },
            ),
        )
        .route(
            "/api/chat/queue/{id}",
            axum::routing::delete(
                |State(d): State<Arc<Accounts>>, Extension(access): Extension<AccessContext>, axum::extract::Path(id): axum::extract::Path<String>| async move {
                    match d.for_actor(&access).discard_queued_message(&id) {
                        Ok(thread) => Json::<ChatThread>(thread).into_response(),
                        Err(error) => chat_error(error),
                    }
                },
            ),
        )
        .route(
            "/api/chat/steer",
            post(
                |State(d): State<Arc<Accounts>>, Extension(access): Extension<AccessContext>, Json(body): Json<SendMessage>| async move {
                    let data = d.for_actor(&access);
                    if let Some(runner) = &d.runner {
                        if !runner_config::sync(&d.platform.app, runner, &access).await {
                            let message = runner_config::failure_message(&d.platform.app, runner, &access).await;
                            return (StatusCode::SERVICE_UNAVAILABLE, Json(serde_json::json!({"error":message}))).into_response();
                        }
                    }
                    match data.steer_message(&body) {
                        Ok(thread) => (StatusCode::ACCEPTED, Json::<ChatThread>(thread)).into_response(),
                        Err(error) => chat_error(error),
                    }
                },
            ),
        )
        .route(
            "/api/chat/approvals/batch",
            post(
                |State(d): State<Arc<Accounts>>, Extension(access): Extension<AccessContext>, Json(body): Json<DecideApprovalBatch>| async move {
                    let actor = access.actor_user_id().to_string();
                    match d.for_actor(&access).decide_approval_batch(
                        &actor,
                        &body.approved_ids,
                        &body.declined_ids,
                    ) {
                        Ok(thread) => Json::<ChatThread>(thread).into_response(),
                        Err(error) => chat_error(error),
                    }
                },
            ),
        )
        .route(
            "/api/chat/approvals/{id}",
            post(
                |State(d): State<Arc<Accounts>>, Extension(access): Extension<AccessContext>, axum::extract::Path(id): axum::extract::Path<String>, Json(body): Json<DecideApproval>| async move {
                    let actor = access.actor_user_id().to_string();
                    let data = d.for_actor(&access);
                    let result = if body.for_turn && body.decision == moss_shell_contract::Decision::Approve {
                        data.decide_approval_for_turn(&actor, &id)
                    } else {
                        data.decide_approval(&actor, &id, body.decision)
                    };
                    match result {
                        Ok(thread) => Json::<ChatThread>(thread).into_response(),
                        Err(error) => chat_error(error),
                    }
                },
            ),
        )
        // Client-side routes (/today, /tasks, ...) load the app page. Unknown API routes and
        // missing files answer 404 instead.
        .fallback_service(
            ServeDir::new(&web)
                .fallback((move |uri: Uri| app_page(uri, index.clone())).into_service()),
        )
        .layer(axum::middleware::from_fn_with_state(
            platform,
            device_access::require_talk_for_agent_writes,
        ))
        .with_state(data);
    match attachments {
        Some(store) => router.merge(moss_chat_attachments::routes(store)),
        None => router,
    }
}

async fn service_worker() -> Response {
    (
        [
            (axum::http::header::CONTENT_TYPE, "text/javascript"),
            (axum::http::header::CACHE_CONTROL, "no-cache"),
        ],
        include_str!("../assets/service-worker.js"),
    )
        .into_response()
}

/// The Settings panes for the pages this person's installed, enabled modules declare.
async fn module_settings_panes(
    slot: crate::modules::Slot,
    access: AccessContext,
    is_admin: bool,
) -> Vec<moss_shell_contract::settings::SettingsPane> {
    tokio::task::spawn_blocking(move || module_settings_panes_now(&slot, &access, is_admin))
        .await
        .unwrap_or_default()
}

fn module_settings_panes_now(
    slot: &crate::modules::Slot,
    access: &AccessContext,
    is_admin: bool,
) -> Vec<moss_shell_contract::settings::SettingsPane> {
    use moss_shell_contract::settings::{module_panes, ModuleSetting};
    let application = slot
        .lock()
        .ok()
        .and_then(|guard| guard.as_ref().map(|m| m.application.clone()));
    let Some(application) = application else {
        return Vec::new();
    };
    let Ok(installed) = application.installer.installed_for(access) else {
        return Vec::new();
    };
    let pages = installed
        .into_iter()
        .filter(|m| !m.is_blocked())
        .filter(|m| {
            application
                .installer
                .switch_state(access, &m.manifest.id)
                .map(|s| s.enabled && !s.blocked)
                .unwrap_or(false)
        })
        .map(|m| {
            m.manifest
                .settings
                .iter()
                .filter_map(|s| {
                    let path = s["path"].as_str()?;
                    // A page the module has no screen for would answer 404 when opened.
                    m.manifest.screens.contains_key(path).then_some(())?;
                    Some(ModuleSetting {
                        module: m.manifest.id.clone(),
                        label: s["label"].as_str()?.to_owned(),
                        path: path.to_owned(),
                        // Like the module catalog: no scope is not a page for everyone.
                        scope: s["scope"].as_str().unwrap_or_default().to_owned(),
                    })
                })
                .collect::<Vec<_>>()
        });
    module_panes(is_admin, pages)
}
