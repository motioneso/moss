//! You / Devices: the actor's approved devices, and the admin's read-only list of everyone's.
//!
//! Every rule lives in [`safety_core::devices`]. No reply carries a token, a hash or a sign-in id.
//! Approving, denying, renaming and removing need an approved device. Each newly approved device
//! is announced in the owner's Main chat, except the browser that creates the account.

use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::Response;
use axum::routing::{get, patch, post};
use axum::{Extension, Router};
use chrono::{DateTime, SecondsFormat, Utc};
use moss_network::config::Config;
use safety_core::access::AccessContext;
use safety_core::admin::admin_context;
use safety_core::db::{DataContext, Database};
use safety_core::devices::{self, DeviceError};
use safety_core::error::{json_reply, ApiError};
use safety_core::http::Platform;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{instance, runner_config};

/// The chat runner's folder, which says whether this server boxes in agents.
#[derive(Clone)]
struct Runner(Option<PathBuf>);

type Shared = State<Arc<Platform>>;
type Reply = Result<Response, DeviceError>;

pub fn routes(platform: Arc<Platform>, runner: Option<PathBuf>) -> Router {
    Router::new()
        .route("/api/me/devices", get(list))
        .route("/api/me/devices/request", post(request).delete(cancel))
        .route("/api/me/devices/{id}/approve", post(approve))
        .route("/api/me/devices/{id}/deny", post(deny))
        .route("/api/me/devices/{id}", patch(rename).delete(remove))
        .route("/api/admin/approved-devices", get(everyone))
        .layer(Extension(Runner(runner)))
        .with_state(platform)
}

/// Says in Main chat that a device was approved. The approval stands when this fails.
async fn announce(database: &Database, actor: Uuid, label: &str) {
    let written = async {
        let access = AccessContext::new(actor, format!("device-notice:{}", Uuid::new_v4()));
        let cx = DataContext::open(database, &access).await.ok()?;
        let main = moss_chat_store::ensure_main(cx.db()).await.ok()?;
        moss_chat_store::insert_assistant_message(
            cx.db(),
            main,
            Uuid::new_v4(),
            &notice_text(label),
            Some(&json!({ "origin": { "version": 1, "kind": "device_approved" } })),
            None,
        )
        .await
        .ok()?;
        cx.commit().await.ok()
    }
    .await;
    if written.is_none() {
        safety_core::diag::step("devices", "notice_failed");
    }
}

/// `label` is one of [`devices::device_label`]'s fixed names, never the browser's own text.
fn notice_text(label: &str) -> String {
    format!(
        "A new device was approved: {label}. If that was not you, remove it under \
         Settings, Devices, and change your password."
    )
}

fn stamp(at: Option<DateTime<Utc>>) -> Option<String> {
    at.map(|at| at.to_rfc3339_opts(SecondsFormat::Millis, true))
}

fn done() -> Response {
    json_reply(200, &json!({ "success": true }))
}

fn device_id(id: &str) -> Result<Uuid, DeviceError> {
    Uuid::parse_str(id).map_err(|_| ApiError::http(404, "No such device").into())
}

/// One string field of a JSON body.
fn field(body: &Bytes, name: &str) -> Result<String, DeviceError> {
    serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|body| body.get(name)?.as_str().map(str::to_string))
        .ok_or_else(|| ApiError::http(400, format!("{name} is required")).into())
}

/// Whether agents on this server are boxed in. False when the runner does not box in its own
/// agents, when a linked Herdr service exists (Moss does not box in linked Herdr agents), or
/// when the server cannot tell.
async fn agents_boxed(
    database: &Database,
    access: &AccessContext,
    runner: Option<&std::path::Path>,
) -> bool {
    if !runner_config::agents_boxed(runner) {
        return false;
    }
    let Ok(cx) = DataContext::open(database, access).await else {
        return false;
    };
    let linked = moss_chat_store::agents::link_owner(cx.db()).await;
    let _ = cx.commit().await;
    matches!(linked, Ok(None))
}

async fn list(
    State(p): Shared,
    Extension(access): Extension<AccessContext>,
    Extension(runner): Extension<Runner>,
    headers: HeaderMap,
) -> Reply {
    let (level, found) = devices::list(&p, &headers, access.actor_user_id()).await?;
    let found: Vec<Value> = found
        .into_iter()
        .map(|device| {
            json!({
                "id": device.id,
                "label": device.label,
                "kind": device.kind,
                "state": device.state,
                "code": device.code,
                "expiresAt": stamp(device.expires_at),
                "createdAt": stamp(Some(device.created_at)),
                "approvedAt": stamp(device.approved_at),
                "lastSeenAt": stamp(device.last_seen_at),
                "current": device.current,
            })
        })
        .collect();
    let boxed = agents_boxed(&p.app, &access, runner.0.as_deref()).await;
    Ok(json_reply(
        200,
        &json!({
            "level": level.as_str(),
            "devices": found,
            "agentsBoxed": boxed,
        }),
    ))
}

async fn request(
    State(p): Shared,
    Extension(access): Extension<AccessContext>,
    headers: HeaderMap,
) -> Reply {
    let plan = devices::plan_request(&p, &headers, access.actor_user_id()).await?;
    let asked = devices::apply_request(&p, plan).await?;
    if let Some(label) = &asked.newly_approved {
        announce(&p.app, access.actor_user_id(), label).await;
    }
    let state = if asked.code.is_some() {
        "pending"
    } else {
        "approved"
    };
    Ok(json_reply(
        200,
        &json!({
            "id": asked.id,
            "state": state,
            "code": asked.code,
            "expiresAt": stamp(asked.expires_at),
        }),
    ))
}

async fn cancel(
    State(p): Shared,
    Extension(access): Extension<AccessContext>,
    headers: HeaderMap,
) -> Reply {
    devices::cancel_request(&p, &headers, access.actor_user_id()).await?;
    Ok(done())
}

async fn approve(
    State(p): Shared,
    Extension(access): Extension<AccessContext>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Reply {
    let actor = access.actor_user_id();
    let talker = devices::talker(&p, &headers, actor).await?;
    let code = field(&body, "code")?;
    let label = devices::approve(&p, talker, actor, device_id(&id)?, &code).await?;
    announce(&p.app, actor, &label).await;
    Ok(done())
}

async fn deny(
    State(p): Shared,
    Extension(access): Extension<AccessContext>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Reply {
    let actor = access.actor_user_id();
    let talker = devices::talker(&p, &headers, actor).await?;
    devices::deny(&p, talker, actor, device_id(&id)?).await?;
    Ok(done())
}

async fn rename(
    State(p): Shared,
    Extension(access): Extension<AccessContext>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Reply {
    let actor = access.actor_user_id();
    let talker = devices::talker(&p, &headers, actor).await?;
    let label = field(&body, "label")?;
    devices::rename(&p, talker, actor, device_id(&id)?, &label).await?;
    Ok(done())
}

async fn remove(
    State(p): Shared,
    Extension(access): Extension<AccessContext>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Reply {
    let actor = access.actor_user_id();
    let talker = devices::talker(&p, &headers, actor).await?;
    devices::remove(&p, talker, actor, device_id(&id)?).await?;
    Ok(done())
}

async fn everyone(State(p): Shared, Extension(access): Extension<AccessContext>) -> Reply {
    admin_context(&p.app, &access).await?.commit().await?;
    let found: Vec<Value> = devices::everyone(&p, access.actor_user_id())
        .await?
        .into_iter()
        .map(|device| {
            json!({
                "ownerName": device.owner_name,
                "label": device.label,
                "kind": device.kind,
                "lastSeenAt": stamp(device.last_seen_at),
            })
        })
        .collect();
    Ok(json_reply(200, &json!({ "devices": found })))
}

const USAGE: &str =
    "usage: moss-server devices approve --account EMAIL --code CODE --instance DIR | --network FILE";

struct Approve {
    account: String,
    code: String,
    network: PathBuf,
}

fn parse(raw: &[String]) -> Result<Approve, String> {
    let mut iter = raw.iter();
    if iter.next().map(String::as_str) != Some("approve") {
        return Err(USAGE.into());
    }
    let (mut account, mut code, mut network) = (None, None, None);
    while let Some(option) = iter.next() {
        let value = iter.next().ok_or(USAGE)?;
        match option.as_str() {
            "--account" => account = Some(value.clone()),
            "--code" => code = Some(value.clone()),
            "--instance" => network = Some(PathBuf::from(value).join(instance::NETWORK_FILE)),
            "--network" => network = Some(PathBuf::from(value)),
            other => return Err(format!("unknown option {other}")),
        }
    }
    match (account, code, network) {
        (Some(account), Some(code), Some(network)) => Ok(Approve {
            account,
            code,
            network,
        }),
        _ => Err(USAGE.into()),
    }
}

/// `moss-server devices approve`, for an account with no approved device left.
pub fn run_cli(raw: Vec<String>) -> Result<(), String> {
    let asked = parse(&raw)?;
    let config = Config::read(&asked.network)?;
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    runtime.block_on(async {
        let platform = config.platform().await?;
        let approved = devices::approve_by_server_command(&platform, &asked.account, &asked.code)
            .await
            .map_err(|_| "Cannot approve the device. Check the database".to_owned())?;
        match approved {
            Some((user, label)) => {
                announce(&platform.app, user, &label).await;
                println!("Approved: {label}");
                Ok(())
            }
            None => Err("no waiting request matches that account and code".into()),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split(' ').map(str::to_string).collect()
    }

    #[test]
    fn approve_needs_an_account_a_code_and_a_server() {
        let asked = parse(&words(
            "approve --account a@b.c --code 001234 --network /x.json",
        ))
        .unwrap();
        assert_eq!(asked.account, "a@b.c");
        assert_eq!(asked.code, "001234");
        assert_eq!(asked.network, PathBuf::from("/x.json"));
        for bad in [
            "approve --account a@b.c --network /x.json",
            "approve --code 001234 --network /x.json",
            "approve --account a@b.c --code 001234",
            "approve --account a@b.c --code 001234 --network",
            "deny --account a@b.c --code 001234 --network /x.json",
        ] {
            assert!(parse(&words(bad)).is_err(), "{bad}");
        }
    }
}

#[cfg(test)]
#[path = "device_routes_gate_tests.rs"]
mod gate_tests;
