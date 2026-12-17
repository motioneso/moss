//! Auto-approve actions (YOLO mode) settings routes, ported from `packages/settings/src/yolo-routes.ts`.
//! Every route here is marked `blocked` (`SelfAuthority`) in `route_catalog_shell`, so Moss can
//! never turn auto-approve on or grant it to an account on its own.
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post, put},
    Extension, Json, Router,
};
use safety_core::{
    access::AccessContext,
    db::{DataContext, Database},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

pub const YOLO_INSTANCE_SETTING_KEY: &str = "yolo.instance_enabled";
pub const YOLO_ALLOWED_PREF_KEY: &str = "yolo.allowed";
pub const YOLO_ENABLED_PREF_KEY: &str = "yolo.enabled";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct YoloSelfState {
    pub allowed: bool,
    pub enabled: bool,
    pub active: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct YoloSettingsResponse {
    pub instance_enabled: bool,
    #[serde(rename = "self")]
    pub self_state: YoloSelfState,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct YoloAdminUserDto {
    pub id: String,
    pub email: String,
    pub name: Option<String>,
    pub status: String,
    pub is_instance_admin: bool,
    pub is_bootstrap_owner: bool,
    pub yolo_allowed: bool,
    pub yolo_enabled: bool,
    pub yolo_active: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct YoloAdminSettingsResponse {
    pub instance_enabled: bool,
    pub users: Vec<YoloAdminUserDto>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PutEnabled {
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PutAllowed {
    allowed: bool,
}

pub fn routes(database: Database) -> Router {
    Router::new()
        .route("/api/me/yolo", get(get_self).put(put_self))
        .route("/api/admin/yolo", get(get_admin))
        .route("/api/admin/yolo/instance", put(put_instance))
        .route("/api/admin/yolo/users/{id}", put(put_user))
        .route("/api/admin/yolo/allow-all", post(allow_all))
        .with_state(database)
}

fn err_reply(status: StatusCode, message: &'static str) -> Response {
    (status, Json(json!({ "message": message }))).into_response()
}

pub fn compose_yolo_active(instance_enabled: bool, allowed: bool, enabled: bool) -> bool {
    instance_enabled && allowed && enabled
}

pub async fn read_master(cx: &DataContext) -> Result<bool, tokio_postgres::Error> {
    Ok(cx
        .db()
        .query_opt(
            "SELECT value FROM app.instance_settings WHERE key = $1",
            &[&YOLO_INSTANCE_SETTING_KEY],
        )
        .await?
        .is_some_and(|row| row.get::<_, Value>(0)["enabled"].as_bool() == Some(true)))
}

pub async fn read_self(cx: &DataContext) -> Result<YoloSettingsResponse, tokio_postgres::Error> {
    let instance_enabled = read_master(cx).await?;
    let rows = cx
        .db()
        .query(
            "SELECT key, value_json FROM app.preferences WHERE owner_user_id = $1 AND key = ANY($2::text[])",
            &[
                &cx.actor_user_id(),
                &vec![YOLO_ALLOWED_PREF_KEY, YOLO_ENABLED_PREF_KEY],
            ],
        )
        .await?;
    let mut allowed = false;
    let mut enabled = false;
    for row in rows {
        let key: &str = row.get(0);
        let val: Value = row.get(1);
        if key == YOLO_ALLOWED_PREF_KEY {
            allowed = val.as_bool() == Some(true);
        } else if key == YOLO_ENABLED_PREF_KEY {
            enabled = val.as_bool() == Some(true);
        }
    }
    Ok(YoloSettingsResponse {
        instance_enabled,
        self_state: YoloSelfState {
            allowed,
            enabled,
            active: compose_yolo_active(instance_enabled, allowed, enabled),
        },
    })
}

/// The single "stop asking me" gate: instance flag, per-user allow, and per-user enable.
pub async fn yolo_active(cx: &DataContext) -> Result<bool, tokio_postgres::Error> {
    Ok(read_self(cx).await?.self_state.active)
}

async fn upsert_pref(
    cx: &DataContext,
    owner: Uuid,
    key: &str,
    value: bool,
) -> Result<(), tokio_postgres::Error> {
    cx.db()
        .execute(
            "INSERT INTO app.preferences (owner_user_id, key, value_json) \
             VALUES ($1, $2, $3) \
             ON CONFLICT (owner_user_id, key) DO UPDATE \
               SET value_json = EXCLUDED.value_json, \
                   revision = app.preferences.revision + 1, \
                   updated_at = now()",
            &[&owner, &key, &json!(value)],
        )
        .await?;
    Ok(())
}

async fn get_self(
    State(database): State<Database>,
    Extension(access): Extension<AccessContext>,
) -> Response {
    let Ok(cx) = DataContext::open(&database, &access).await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Settings unavailable");
    };
    let Ok(state) = read_self(&cx).await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Settings unavailable");
    };
    let _ = cx.commit().await;
    Json(state).into_response()
}

async fn put_self(
    State(database): State<Database>,
    Extension(access): Extension<AccessContext>,
    Json(body): Json<PutEnabled>,
) -> Response {
    let Ok(cx) = DataContext::open(&database, &access).await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Settings unavailable");
    };
    let Ok(current) = read_self(&cx).await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Settings unavailable");
    };
    if body.enabled && !current.self_state.allowed {
        return err_reply(
            StatusCode::FORBIDDEN,
            "Auto-approve actions is not enabled for this account",
        );
    }
    if upsert_pref(
        &cx,
        access.actor_user_id(),
        YOLO_ENABLED_PREF_KEY,
        body.enabled,
    )
    .await
    .is_err()
    {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Settings unavailable");
    }
    let Ok(updated) = read_self(&cx).await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Settings unavailable");
    };
    if cx.commit().await.is_err() {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Settings unavailable");
    }
    Json(updated).into_response()
}

async fn ensure_admin(cx: &DataContext) -> Result<(), Response> {
    let is_admin = cx
        .db()
        .query_one("SELECT app.current_actor_is_admin()", &[])
        .await
        .map_err(|_| err_reply(StatusCode::SERVICE_UNAVAILABLE, "Settings unavailable"))?
        .get::<_, bool>(0);
    if !is_admin {
        return Err(err_reply(
            StatusCode::FORBIDDEN,
            "Instance admin permission is required",
        ));
    }
    Ok(())
}

async fn read_admin_view(
    database: &Database,
    access: &AccessContext,
) -> Result<YoloAdminSettingsResponse, Response> {
    let cx = DataContext::open(database, access)
        .await
        .map_err(|_| err_reply(StatusCode::SERVICE_UNAVAILABLE, "Settings unavailable"))?;
    ensure_admin(&cx).await?;
    let instance_enabled = read_master(&cx)
        .await
        .map_err(|_| err_reply(StatusCode::SERVICE_UNAVAILABLE, "Settings unavailable"))?;
    let user_rows = cx
        .db()
        .query(
            "SELECT id, email, name, status::text, is_instance_admin, is_bootstrap_owner \
             FROM app.list_all_users() ORDER BY created_at, id",
            &[],
        )
        .await
        .map_err(|_| err_reply(StatusCode::SERVICE_UNAVAILABLE, "Settings unavailable"))?;
    let _ = cx.commit().await;

    let mut users = Vec::with_capacity(user_rows.len());
    for row in user_rows {
        let uid: Uuid = row.get(0);
        let scoped = AccessContext::new(uid, format!("yolo:admin:{}", access.request_id()));
        let ucx = DataContext::open(database, &scoped)
            .await
            .map_err(|_| err_reply(StatusCode::SERVICE_UNAVAILABLE, "Settings unavailable"))?;
        let state = read_self(&ucx)
            .await
            .map_err(|_| err_reply(StatusCode::SERVICE_UNAVAILABLE, "Settings unavailable"))?;
        let _ = ucx.commit().await;
        users.push(YoloAdminUserDto {
            id: uid.to_string(),
            email: row.get(1),
            name: row.get(2),
            status: row.get(3),
            is_instance_admin: row.get(4),
            is_bootstrap_owner: row.get(5),
            yolo_allowed: state.self_state.allowed,
            yolo_enabled: state.self_state.enabled,
            yolo_active: compose_yolo_active(
                instance_enabled,
                state.self_state.allowed,
                state.self_state.enabled,
            ),
        });
    }
    Ok(YoloAdminSettingsResponse {
        instance_enabled,
        users,
    })
}

async fn get_admin(
    State(database): State<Database>,
    Extension(access): Extension<AccessContext>,
) -> Response {
    match read_admin_view(&database, &access).await {
        Ok(view) => Json(view).into_response(),
        Err(resp) => resp,
    }
}

async fn put_instance(
    State(database): State<Database>,
    Extension(access): Extension<AccessContext>,
    Json(body): Json<PutEnabled>,
) -> Response {
    let Ok(cx) = DataContext::open(&database, &access).await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Settings unavailable");
    };
    if let Err(resp) = ensure_admin(&cx).await {
        return resp;
    }
    if cx
        .db()
        .execute(
            "INSERT INTO app.instance_settings (key, value, updated_by_user_id) \
             VALUES ($1, $2, $3) \
             ON CONFLICT (key) DO UPDATE \
               SET value = EXCLUDED.value, \
                   updated_by_user_id = EXCLUDED.updated_by_user_id, \
                   updated_at = now()",
            &[
                &YOLO_INSTANCE_SETTING_KEY,
                &json!({ "enabled": body.enabled }),
                &access.actor_user_id(),
            ],
        )
        .await
        .is_err()
    {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Settings unavailable");
    }
    if body.enabled {
        let _ = upsert_pref(&cx, access.actor_user_id(), YOLO_ALLOWED_PREF_KEY, true).await;
        let _ = upsert_pref(&cx, access.actor_user_id(), YOLO_ENABLED_PREF_KEY, true).await;
    }
    if safety_core::server_log::record(
        &cx,
        safety_core::server_log::AUTO_APPROVE,
        safety_core::server_log::Target::Setting("auto_approve"),
        json!({ "on": body.enabled }),
    )
    .await
    .is_err()
    {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Settings unavailable");
    }
    if cx.commit().await.is_err() {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Settings unavailable");
    }
    match read_admin_view(&database, &access).await {
        Ok(view) => Json(view).into_response(),
        Err(resp) => resp,
    }
}

async fn put_user(
    State(database): State<Database>,
    Extension(access): Extension<AccessContext>,
    Path(id): Path<String>,
    Json(body): Json<PutAllowed>,
) -> Response {
    let Ok(target_id) = Uuid::parse_str(&id) else {
        return err_reply(StatusCode::NOT_FOUND, "User not found");
    };
    let Ok(cx) = DataContext::open(&database, &access).await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Settings unavailable");
    };
    if let Err(resp) = ensure_admin(&cx).await {
        return resp;
    }
    let exists = cx
        .db()
        .query_opt("SELECT 1 FROM app.get_user_by_id($1::uuid)", &[&target_id])
        .await
        .ok()
        .flatten()
        .is_some();
    let _ = cx.commit().await;
    if !exists {
        return err_reply(StatusCode::NOT_FOUND, "User not found");
    }
    let scoped = AccessContext::new(target_id, "yolo:admin");
    let Ok(ucx) = DataContext::open(&database, &scoped).await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Settings unavailable");
    };
    if upsert_pref(&ucx, target_id, YOLO_ALLOWED_PREF_KEY, body.allowed)
        .await
        .is_err()
    {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Settings unavailable");
    }
    if !body.allowed
        && upsert_pref(&ucx, target_id, YOLO_ENABLED_PREF_KEY, false)
            .await
            .is_err()
    {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Settings unavailable");
    }
    if ucx.commit().await.is_err() {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Settings unavailable");
    }
    match read_admin_view(&database, &access).await {
        Ok(view) => Json(view).into_response(),
        Err(resp) => resp,
    }
}

async fn allow_all(
    State(database): State<Database>,
    Extension(access): Extension<AccessContext>,
) -> Response {
    let Ok(cx) = DataContext::open(&database, &access).await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Settings unavailable");
    };
    if let Err(resp) = ensure_admin(&cx).await {
        return resp;
    }
    let Ok(rows) = cx
        .db()
        .query(
            "SELECT id FROM app.list_all_users() WHERE NOT is_instance_admin",
            &[],
        )
        .await
    else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "Settings unavailable");
    };
    let _ = cx.commit().await;
    for row in rows {
        let uid: Uuid = row.get(0);
        if let Ok(ucx) = DataContext::open(&database, &AccessContext::new(uid, "yolo:admin")).await
        {
            let _ = upsert_pref(&ucx, uid, YOLO_ALLOWED_PREF_KEY, true).await;
            let _ = ucx.commit().await;
        }
    }
    safety_core::server_log::note(
        &database,
        &access,
        safety_core::server_log::AUTO_APPROVE_ALL,
        safety_core::server_log::Target::Setting("auto_approve"),
        json!({}),
    )
    .await;
    match read_admin_view(&database, &access).await {
        Ok(view) => Json(view).into_response(),
        Err(resp) => resp,
    }
}
