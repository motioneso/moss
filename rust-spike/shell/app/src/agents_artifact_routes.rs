//! Daily work Phase 4 (Stage 2A-1) proof, artifact, picture and artifact-reply routes:
//! - `GET /api/agents/tasks/{task_ref}/evidence`: linked account only, outside-content read
//! - `GET /api/agents/artifacts/{id}/versions/{v}`: linked account only, outside-content read
//! - `GET /api/agents/artifacts/{id}/versions/{v}/files/{name}`: linked account only, blocked (`InternalTransport`)
//! - `POST /api/agents/artifacts/{id}/versions/{v}/reply`: linked account only, blocked (`SelfAuthority`)

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use axum::body::{Body, Bytes};
use axum::extract::{rejection::JsonRejection, Path, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::Response;
use axum::{Extension, Json};
use moss_agent_backend::{
    validate_artifact_filename, AgentBackend, Artifact, BackendError, BlockKind, ByteStream,
    CalloutTone, ChartKind, FormFieldKind, OwnerId, RecipeBlock, RecipeImage, TextAlign,
    MAX_TEXT_CHARS,
};
use safety_core::access::AccessContext;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::io::{AsyncRead, ReadBuf};

use crate::agents_routes::{err_reply, json_reply, secs, AgentsApi};
use crate::agents_task_routes::{
    overview_error_reply, require_owner, TaskRouteEnv, UNCERTAIN_REPLY,
};
use crate::Accounts;

pub(crate) const AGENTS_ARTIFACT_REPLY: &str = "agents.artifact_reply";

/// Longest block id a reply may name. The service cuts longer ones.
const MAX_BLOCK_CHARS: usize = 300;
const PICTURE_CHUNK: usize = 64 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactReplyBody {
    pub text: String,
    #[serde(default)]
    pub block: Option<String>,
}

fn error_reply(err: BackendError, not_found: &str, refused: (StatusCode, &str)) -> Response {
    match err {
        BackendError::WrongOwner => err_reply(
            StatusCode::FORBIDDEN,
            "Only the linked account can access agents",
        ),
        BackendError::NotLinked | BackendError::NotFound => {
            err_reply(StatusCode::NOT_FOUND, not_found)
        }
        BackendError::Down | BackendError::WrongVersion(_) => {
            err_reply(StatusCode::SERVICE_UNAVAILABLE, "herdr is not reachable")
        }
        BackendError::Uncertain => err_reply(StatusCode::GATEWAY_TIMEOUT, UNCERTAIN_REPLY),
        BackendError::Refused(_) => err_reply(refused.0, refused.1),
    }
}

/// The checked target of an artifact route: the owner, the backend and the live artifact.
struct ArtifactTarget {
    owner: OwnerId,
    backend: Arc<dyn AgentBackend>,
    artifact: Artifact,
}

/// Finds artifact `id` in the live overview and checks that it has version `version`.
async fn find_artifact(
    env: &dyn TaskRouteEnv,
    owner: OwnerId,
    id: &str,
    version: u32,
) -> Result<ArtifactTarget, Response> {
    let Some(backend) = env.backend().await else {
        return Err(err_reply(
            StatusCode::SERVICE_UNAVAILABLE,
            "herdr is not reachable",
        ));
    };
    let overview = backend
        .overview(&owner)
        .await
        .map_err(overview_error_reply)?;
    let artifact = overview
        .artifacts
        .into_iter()
        .find(|a| a.id == id && (1..=a.version).contains(&version))
        .ok_or_else(|| err_reply(StatusCode::NOT_FOUND, "Artifact not found"))?;
    Ok(ArtifactTarget {
        owner,
        backend,
        artifact,
    })
}

fn artifact_json(a: &Artifact) -> Value {
    json!({
        "id": a.id,
        "title": a.title,
        "space": a.space.0,
        "at": secs(Some(a.at)),
        "by": a.by,
        "version": a.version,
    })
}

fn image_json(image: &RecipeImage) -> Value {
    json!({
        "src": image.src,
        "caption": image.caption,
        "width": image.width,
        "height": image.height,
    })
}

fn blocks_json(blocks: &[RecipeBlock]) -> Vec<Value> {
    blocks.iter().map(block_json).collect()
}

fn block_json(block: &RecipeBlock) -> Value {
    let mut out = match &block.kind {
        BlockKind::Heading { text, level } => {
            json!({ "type": "heading", "text": text, "level": level })
        }
        BlockKind::Text { md } => json!({ "type": "text", "md": md }),
        BlockKind::List { items, ordered } => {
            json!({ "type": "list", "items": items, "ordered": ordered })
        }
        BlockKind::Table { columns, rows } => json!({
            "type": "table",
            "columns": columns.iter().map(|c| json!({
                "label": c.label,
                "align": c.align.map(|a| match a {
                    TextAlign::Left => "left",
                    TextAlign::Center => "center",
                    TextAlign::Right => "right",
                }),
            })).collect::<Vec<_>>(),
            "rows": rows,
        }),
        BlockKind::Chart {
            kind,
            labels,
            series,
        } => json!({
            "type": "chart",
            "kind": match kind {
                ChartKind::Bar => "bar",
                ChartKind::Line => "line",
                ChartKind::Pie => "pie",
            },
            "labels": labels,
            "series": series.iter().map(|s| json!({
                "name": s.name,
                "values": s.values,
            })).collect::<Vec<_>>(),
        }),
        BlockKind::Stats { items } => json!({
            "type": "stats",
            "items": items.iter().map(|i| json!({
                "label": i.label,
                "value": i.value,
                "note": i.note,
            })).collect::<Vec<_>>(),
        }),
        BlockKind::Image(image) => json!({ "type": "image", "image": image_json(image) }),
        BlockKind::Pair { before, after } => json!({
            "type": "pair",
            "before": image_json(before),
            "after": image_json(after),
        }),
        BlockKind::Code { text, lang } => json!({ "type": "code", "text": text, "lang": lang }),
        BlockKind::Callout { tone, title, md } => json!({
            "type": "callout",
            "tone": match tone {
                CalloutTone::Info => "info",
                CalloutTone::Good => "good",
                CalloutTone::Warn => "warn",
                CalloutTone::Bad => "bad",
            },
            "title": title,
            "md": md,
        }),
        BlockKind::Columns { columns } => json!({
            "type": "columns",
            "columns": columns.iter().map(|c| blocks_json(c)).collect::<Vec<_>>(),
        }),
        BlockKind::Tabs { tabs } => json!({
            "type": "tabs",
            "tabs": tabs.iter().map(|t| json!({
                "label": t.label,
                "blocks": blocks_json(&t.blocks),
            })).collect::<Vec<_>>(),
        }),
        BlockKind::Details { summary, blocks } => json!({
            "type": "details",
            "summary": summary,
            "blocks": blocks_json(blocks),
        }),
        BlockKind::Divider => json!({ "type": "divider" }),
        BlockKind::Choice { question, options } => json!({
            "type": "choice",
            "question": question,
            "options": options.iter().map(|o| json!({
                "label": o.label,
                "description": o.description,
            })).collect::<Vec<_>>(),
        }),
        BlockKind::Form {
            title,
            fields,
            submit,
        } => json!({
            "type": "form",
            "title": title,
            "fields": fields.iter().map(|f| json!({
                "name": f.name,
                "label": f.label,
                "kind": match f.kind {
                    FormFieldKind::Text => "text",
                    FormFieldKind::Textarea => "textarea",
                    FormFieldKind::Select => "select",
                    FormFieldKind::Checkbox => "checkbox",
                },
                "options": f.options,
            })).collect::<Vec<_>>(),
            "submit": submit,
        }),
        BlockKind::Button { label, reply } => {
            json!({ "type": "button", "label": label, "reply": reply })
        }
        BlockKind::Unknown { .. } => json!({ "type": "unknown" }),
    };
    out["id"] = json!(block.id);
    out
}

/// Streams a picture to the browser in chunks, so its size never matters to the server's memory.
struct PictureStream {
    bytes: ByteStream,
    buf: Box<[u8]>,
}

impl futures_core::Stream for PictureStream {
    type Item = std::io::Result<Bytes>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = &mut *self;
        let mut buf = ReadBuf::new(&mut this.buf);
        match this.bytes.as_mut().poll_read(cx, &mut buf) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Err(err)) => Poll::Ready(Some(Err(err))),
            Poll::Ready(Ok(())) if buf.filled().is_empty() => Poll::Ready(None),
            Poll::Ready(Ok(())) => Poll::Ready(Some(Ok(Bytes::copy_from_slice(buf.filled())))),
        }
    }
}

pub async fn get_evidence(
    State(accounts): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
    Path(task_ref): Path<String>,
) -> Response {
    handle_get_evidence_with(&AgentsApi::from_accounts(&accounts), &access, &task_ref).await
}

pub async fn get_artifact(
    State(accounts): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
    Path((id, version)): Path<(String, u32)>,
) -> Response {
    handle_get_artifact_with(&AgentsApi::from_accounts(&accounts), &access, &id, version).await
}

pub async fn get_artifact_file(
    State(accounts): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
    Path((id, version, name)): Path<(String, u32, String)>,
) -> Response {
    let api = AgentsApi::from_accounts(&accounts);
    handle_get_artifact_file_with(&api, &access, &id, version, &name).await
}

pub async fn post_artifact_reply(
    State(accounts): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
    Path((id, version)): Path<(String, u32)>,
    body: Result<Json<ArtifactReplyBody>, JsonRejection>,
) -> Response {
    handle_post_artifact_reply_with(
        &AgentsApi::from_accounts(&accounts),
        &access,
        &id,
        version,
        body.map(|Json(b)| b).map_err(|_| ()),
    )
    .await
}

pub(crate) async fn handle_get_evidence_with(
    env: &dyn TaskRouteEnv,
    access: &AccessContext,
    task_ref: &str,
) -> Response {
    let owner = match require_owner(env, access).await {
        Ok(id) => OwnerId(id),
        Err(reply) => return reply,
    };
    let Some(backend) = env.backend().await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "herdr is not reachable");
    };
    let overview = match backend.overview(&owner).await {
        Ok(ov) => ov,
        Err(err) => return overview_error_reply(err),
    };
    if !overview.tasks.iter().any(|t| t.reference == task_ref) {
        return err_reply(StatusCode::NOT_FOUND, "Task not found");
    }
    let evidence = match backend.task_evidence(&owner, task_ref).await {
        Ok(e) => e,
        Err(err) => {
            return error_reply(
                err,
                "Task not found",
                (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "herdr refused to read the proof",
                ),
            )
        }
    };
    // The service names the proof only by id. Its version and space come from the live overview.
    let proof = evidence.proof.as_ref().map(|id| {
        overview
            .artifacts
            .iter()
            .find(|a| a.id == *id)
            .map(artifact_json)
            .unwrap_or_else(|| json!({ "id": id, "version": Value::Null }))
    });
    json_reply(
        StatusCode::OK,
        json!({
            "ref": task_ref,
            "summary": evidence.summary,
            "details": evidence.details,
            "proof": proof,
        }),
    )
}

pub(crate) async fn handle_get_artifact_with(
    env: &dyn TaskRouteEnv,
    access: &AccessContext,
    id: &str,
    version: u32,
) -> Response {
    let owner = match require_owner(env, access).await {
        Ok(id) => OwnerId(id),
        Err(reply) => return reply,
    };
    let target = match find_artifact(env, owner, id, version).await {
        Ok(t) => t,
        Err(reply) => return reply,
    };
    let recipe = match target
        .backend
        .artifact_get(&target.owner, id, version)
        .await
    {
        Ok(recipe) => Some(recipe),
        // The overview lists this artifact, so a missing recipe means it is an older web page.
        Err(BackendError::NotFound) => None,
        Err(err) => {
            return error_reply(
                err,
                "Artifact not found",
                (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Moss can't read this one. Open it in the Herdr window.",
                ),
            )
        }
    };
    json_reply(
        StatusCode::OK,
        json!({
            "artifact": artifact_json(&target.artifact),
            "version": version,
            "blocks": recipe.map(|r| blocks_json(&r.blocks)),
        }),
    )
}

pub(crate) async fn handle_get_artifact_file_with(
    env: &dyn TaskRouteEnv,
    access: &AccessContext,
    id: &str,
    version: u32,
    name: &str,
) -> Response {
    let owner = match require_owner(env, access).await {
        Ok(id) => OwnerId(id),
        Err(reply) => return reply,
    };
    if validate_artifact_filename(name).is_err() {
        return err_reply(StatusCode::BAD_REQUEST, "Not a picture file name");
    }
    let target = match find_artifact(env, owner, id, version).await {
        Ok(t) => t,
        Err(reply) => return reply,
    };
    let file = match target
        .backend
        .artifact_file(&target.owner, id, version, name)
        .await
    {
        Ok(file) => file,
        Err(err) => {
            return error_reply(
                err,
                "Picture not found",
                (
                    StatusCode::UNSUPPORTED_MEDIA_TYPE,
                    "Only PNG, JPEG, GIF and WebP pictures are shown",
                ),
            )
        }
    };
    let mut reply = Response::new(Body::from_stream(PictureStream {
        bytes: file.bytes,
        buf: vec![0; PICTURE_CHUNK].into_boxed_slice(),
    }));
    let headers = reply.headers_mut();
    for (name, value) in [
        (header::CONTENT_TYPE, file.image_type.content_type()),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (
            header::CONTENT_SECURITY_POLICY,
            "sandbox; default-src 'none'",
        ),
        (header::CACHE_CONTROL, "no-store"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    reply
}

pub(crate) async fn handle_post_artifact_reply_with(
    env: &dyn TaskRouteEnv,
    access: &AccessContext,
    id: &str,
    version: u32,
    body: Result<ArtifactReplyBody, ()>,
) -> Response {
    // The owner check comes before the body, so other accounts always receive 403.
    let owner = match require_owner(env, access).await {
        Ok(id) => OwnerId(id),
        Err(reply) => return reply,
    };
    let Ok(body) = body else {
        return err_reply(StatusCode::BAD_REQUEST, "Invalid request body");
    };
    let text = body.text.trim();
    if text.is_empty() {
        return err_reply(StatusCode::BAD_REQUEST, "Reply text is required");
    }
    if text.chars().count() > MAX_TEXT_CHARS {
        return err_reply(
            StatusCode::BAD_REQUEST,
            &format!("Reply must be at most {MAX_TEXT_CHARS} characters"),
        );
    }
    let block = body
        .block
        .as_deref()
        .map(str::trim)
        .filter(|b| !b.is_empty());
    if block.is_some_and(|b| b.chars().count() > MAX_BLOCK_CHARS) {
        return err_reply(StatusCode::BAD_REQUEST, "Block id is too long");
    }
    let target = match find_artifact(env, owner, id, version).await {
        Ok(t) => t,
        Err(reply) => return reply,
    };
    if let Err(err) = target
        .backend
        .artifact_reply(&target.owner, id, version, text, block)
        .await
    {
        return error_reply(
            err,
            "Artifact not found",
            (StatusCode::UNPROCESSABLE_ENTITY, "herdr refused the reply"),
        );
    }

    // An artifact id is made from its title, so the log names only the space and version.
    env.log_event(
        access,
        AGENTS_ARTIFACT_REPLY,
        json!({ "space_id": target.artifact.space.0, "version": version }),
    )
    .await;

    json_reply(StatusCode::OK, json!({ "sent": true }))
}
