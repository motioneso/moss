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
    validate_artifact_filename, validate_artifact_id, AgentBackend, Artifact, BackendError,
    BlockKind, ByteStream, CalloutTone, ChartKind, FormFieldKind, OwnerId, RecipeBlock,
    RecipeImage, TextAlign, MAX_TEXT_CHARS,
};
use moss_chat_store::agents::{ActionOutcome, ActionTargetKind, AgentAction};
use safety_core::access::AccessContext;
use safety_core::devices::Talker;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::io::ReadBuf;
use uuid::Uuid;

use crate::agents_routes::{backend_action_outcome, err_reply, json_reply, secs, AgentsApi};
use crate::agents_task_routes::{
    overview_error_reply, parse_delete_body, require_owner, AccountsDeleteEnv, DeleteAgentItemBody,
    TaskRouteEnv, DELETE_UNCERTAIN_REPLY, UNCERTAIN_REPLY,
};
use crate::Accounts;

pub(crate) const AGENTS_ARTIFACT_REPLY: &str = "agents.artifact_reply";
pub(crate) const AGENTS_ARTIFACT_DELETE: &str = "agents.artifact_delete";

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
    // An id listed twice (two linked machines) names no one artifact, so it is refused.
    let mut listed = overview.artifacts.into_iter().filter(|a| a.id == id);
    let artifact = match (listed.next(), listed.next()) {
        (Some(a), None) if (1..=a.version).contains(&version) => a,
        _ => return Err(err_reply(StatusCode::NOT_FOUND, "Artifact not found")),
    };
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
    talker: Option<Extension<Talker>>,
    Path((id, version)): Path<(String, u32)>,
    body: Result<Json<ArtifactReplyBody>, JsonRejection>,
) -> Response {
    handle_post_artifact_reply_with_device(
        &AgentsApi::from_accounts(&accounts),
        &access,
        &id,
        version,
        body.map(|Json(b)| b).map_err(|_| ()),
        talker.map(|Extension(t)| t.device_id()),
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

#[cfg(test)]
pub(crate) async fn handle_post_artifact_reply_with(
    env: &dyn TaskRouteEnv,
    access: &AccessContext,
    id: &str,
    version: u32,
    body: Result<ArtifactReplyBody, ()>,
) -> Response {
    handle_post_artifact_reply_with_device(env, access, id, version, body, None).await
}

pub(crate) async fn handle_post_artifact_reply_with_device(
    env: &dyn TaskRouteEnv,
    access: &AccessContext,
    id: &str,
    version: u32,
    body: Result<ArtifactReplyBody, ()>,
    device_id: Option<Uuid>,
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
    let action_id = match env
        .start_action(
            access,
            AgentAction::ArtifactReply,
            Some((ActionTargetKind::Artifact, id)),
            device_id,
        )
        .await
    {
        Ok(id) => id,
        Err(reply) => return reply,
    };
    if let Err(err) = target
        .backend
        .artifact_reply(&target.owner, id, version, text, block)
        .await
    {
        env.finish_action(access, action_id, backend_action_outcome(&err))
            .await;
        return error_reply(
            err,
            "Artifact not found",
            (StatusCode::UNPROCESSABLE_ENTITY, "herdr refused the reply"),
        );
    }
    env.finish_action(access, action_id, ActionOutcome::Done)
        .await;

    // An artifact id is made from its title, so the log names only the space and version.
    env.log_event(
        access,
        AGENTS_ARTIFACT_REPLY,
        json!({ "space_id": target.artifact.space.0, "version": version }),
    )
    .await;

    json_reply(StatusCode::OK, json!({ "sent": true }))
}

pub async fn delete_artifact(
    State(accounts): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
    talker: Option<Extension<Talker>>,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    handle_delete_artifact_with_device(
        &AccountsDeleteEnv::from_accounts(&accounts),
        &access,
        &id,
        parse_delete_body(&body),
        talker.map(|Extension(t)| t.device_id()),
    )
    .await
}

pub(crate) async fn handle_delete_artifact_with_device(
    env: &dyn TaskRouteEnv,
    access: &AccessContext,
    id: &str,
    body: Result<DeleteAgentItemBody, ()>,
    device_id: Option<Uuid>,
) -> Response {
    let owner = match require_owner(env, access).await {
        Ok(id) => OwnerId(id),
        Err(reply) => return reply,
    };
    let Ok(body) = body else {
        return err_reply(StatusCode::BAD_REQUEST, "Invalid request body");
    };
    if validate_artifact_id(id).is_err() {
        return err_reply(StatusCode::BAD_REQUEST, "Invalid artifact id");
    }
    let Some(backend) = env.backend().await else {
        return err_reply(StatusCode::SERVICE_UNAVAILABLE, "herdr is not reachable");
    };
    let overview = match backend.overview(&owner).await {
        Ok(ov) => ov,
        Err(err) => return overview_error_reply(err),
    };
    let mut listed = overview.artifacts.into_iter().filter(|a| a.id == id);
    let artifact = match (listed.next(), listed.next()) {
        (Some(a), None) => a,
        _ => return err_reply(StatusCode::NOT_FOUND, "Artifact not found"),
    };
    if env.ask_before_delete(access).await && !body.confirmed {
        return json_reply(
            StatusCode::CONFLICT,
            json!({
                "error": "Confirm before deleting this artifact",
                "code": "confirm_first",
            }),
        );
    }
    let action_id = match env
        .start_action(
            access,
            AgentAction::ArtifactDelete,
            Some((ActionTargetKind::Artifact, id)),
            device_id,
        )
        .await
    {
        Ok(id) => id,
        Err(reply) => return reply,
    };
    let result = backend.artifact_delete(&owner, id).await;
    let outcome = match &result {
        Ok(()) => ActionOutcome::Done,
        Err(err) => backend_action_outcome(err),
    };
    env.finish_action(access, action_id, outcome).await;
    match result {
        Ok(()) => {
            env.log_event(
                access,
                AGENTS_ARTIFACT_DELETE,
                json!({ "space_id": artifact.space.0, "versions": artifact.version }),
            )
            .await;
            json_reply(StatusCode::OK, json!({ "ok": true }))
        }
        Err(BackendError::WrongOwner) => err_reply(
            StatusCode::FORBIDDEN,
            "Only the linked account can access agents",
        ),
        Err(BackendError::NotLinked | BackendError::NotFound) => {
            err_reply(StatusCode::NOT_FOUND, "Artifact not found")
        }
        Err(BackendError::Down | BackendError::WrongVersion(_)) => {
            err_reply(StatusCode::SERVICE_UNAVAILABLE, "herdr is not reachable")
        }
        Err(BackendError::Uncertain) => {
            err_reply(StatusCode::GATEWAY_TIMEOUT, DELETE_UNCERTAIN_REPLY)
        }
        Err(BackendError::Refused(_)) => err_reply(
            StatusCode::UNPROCESSABLE_ENTITY,
            "herdr could not delete this artifact",
        ),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::time::SystemTime;

    use axum::body::to_bytes;
    use axum::http::{Method, Request};
    use axum::routing::get;
    use axum::Router;
    use moss_agent_backend::fake::FakeBackend;
    use moss_agent_backend::{
        Artifact, Machine, Overview, Recipe, RecipeBlock, Space, SpaceId, Status, Task,
        TaskEvidence,
    };
    use moss_module_host::manifest::{BlockedReason, RouteChatClass, RouteContentOrigin};
    use tower::ServiceExt;
    use uuid::Uuid;

    use super::*;
    use crate::route_catalog_shell::build_shipping_catalog;

    const ID: &str = "proof-al-2";

    struct Env {
        owner: Uuid,
        backend: Arc<FakeBackend>,
        logs: Mutex<Vec<(String, Value)>>,
    }

    #[async_trait::async_trait]
    impl TaskRouteEnv for Env {
        async fn linked_owner(&self, _access: &AccessContext) -> Result<Option<Uuid>, Response> {
            Ok(Some(self.owner))
        }

        async fn backend(&self) -> Option<Arc<dyn AgentBackend>> {
            Some(self.backend.clone())
        }

        async fn log_event(&self, _access: &AccessContext, action: &str, metadata: Value) {
            self.logs
                .lock()
                .unwrap()
                .push((action.to_owned(), metadata));
        }
    }

    fn setup() -> (Arc<Env>, AccessContext) {
        let owner = Uuid::new_v4();
        let artifact = |id: &str, version| Artifact {
            id: id.into(),
            title: "AL-2 proof".into(),
            space: SpaceId("alpha".into()),
            at: SystemTime::UNIX_EPOCH,
            by: "worker".into(),
            version,
            machine: None,
        };
        let overview = Overview {
            machines: vec![Machine {
                id: "m:local".into(),
                label: "This server".into(),
                online: true,
            }],
            spaces: Vec::<Space>::new(),
            tasks: vec![Task {
                reference: "AL-2".into(),
                title: "Ready task".into(),
                space: SpaceId("alpha".into()),
                status: Status::Ready,
                status_line: None,
                progress: None,
                needs: None,
                chat: None,
                updated_at: None,
                done_at: None,
                agent_running: false,
                summary: None,
            }],
            artifacts: vec![
                artifact(ID, 2),
                artifact("page-only", 1),
                artifact("twice", 1),
                artifact("twice", 1),
            ],
        };
        let fake = Arc::new(FakeBackend::new(OwnerId(owner), overview, vec![]));
        fake.set_recipe(
            ID,
            2,
            Recipe {
                version: 2,
                blocks: vec![RecipeBlock {
                    id: Some("b1".into()),
                    kind: BlockKind::Text {
                        md: "<script>alert(1)</script>".into(),
                    },
                }],
            },
        );
        fake.set_recipe(
            "unlisted",
            1,
            Recipe {
                version: 1,
                blocks: vec![],
            },
        );
        fake.set_evidence(
            "AL-2",
            TaskEvidence {
                summary: "Done".into(),
                details: "- one".into(),
                proof: Some(ID.into()),
            },
        );
        fake.set_artifact_file(ID, 2, "ok.png", b"\x89PNG\r\n\x1a\nbody".to_vec());
        fake.set_artifact_file(
            ID,
            2,
            "renamed-svg.png",
            b"<svg xmlns='http://www.w3.org/2000/svg' onload='alert(1)'/>".to_vec(),
        );
        let env = Arc::new(Env {
            owner,
            backend: fake,
            logs: Mutex::new(Vec::new()),
        });
        (env, AccessContext::new(owner, "phase4-owner"))
    }

    async fn read_json(resp: Response) -> (StatusCode, Value) {
        let status = resp.status();
        let bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    fn reply_body(text: &str) -> Result<ArtifactReplyBody, ()> {
        Ok(ArtifactReplyBody {
            text: text.into(),
            block: Some("b1".into()),
        })
    }

    #[tokio::test]
    async fn another_account_gets_403_on_every_route() {
        let (env, _) = setup();
        let other = AccessContext::new(Uuid::new_v4(), "phase4-other");
        let replies = [
            handle_get_evidence_with(env.as_ref(), &other, "AL-2").await,
            handle_get_artifact_with(env.as_ref(), &other, ID, 2).await,
            handle_get_artifact_file_with(env.as_ref(), &other, ID, 2, "ok.png").await,
            handle_post_artifact_reply_with(env.as_ref(), &other, ID, 2, Err(())).await,
        ];
        for reply in replies {
            assert_eq!(reply.status(), StatusCode::FORBIDDEN);
        }
        assert!(env.backend.artifact_replies().is_empty());
    }

    #[tokio::test]
    async fn evidence_names_the_live_proof_version() {
        let (env, access) = setup();
        let (st, body) =
            read_json(handle_get_evidence_with(env.as_ref(), &access, "AL-2").await).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(body["proof"]["id"], ID);
        assert_eq!(body["proof"]["version"], 2);

        let (st, _) =
            read_json(handle_get_evidence_with(env.as_ref(), &access, "AL-9").await).await;
        assert_eq!(st, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn artifact_reads_stay_inside_the_live_overview() {
        let (env, access) = setup();
        for (id, version) in [("unlisted", 1), (ID, 3), (ID, 0), ("twice", 1)] {
            let reply = handle_get_artifact_with(env.as_ref(), &access, id, version).await;
            assert_eq!(reply.status(), StatusCode::NOT_FOUND, "{id} v{version}");
        }

        let (st, body) =
            read_json(handle_get_artifact_with(env.as_ref(), &access, ID, 2).await).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(body["blocks"][0]["md"], "<script>alert(1)</script>");

        // A listed artifact with no recipe is an older web page.
        let (st, body) =
            read_json(handle_get_artifact_with(env.as_ref(), &access, "page-only", 1).await).await;
        assert_eq!(st, StatusCode::OK);
        assert!(body["blocks"].is_null());
    }

    #[tokio::test]
    async fn pictures_are_served_with_locked_down_headers() {
        let (env, access) = setup();
        let reply = handle_get_artifact_file_with(env.as_ref(), &access, ID, 2, "ok.png").await;
        assert_eq!(reply.status(), StatusCode::OK);
        assert_eq!(reply.headers()[header::CONTENT_TYPE], "image/png");
        assert_eq!(reply.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(
            reply.headers()[header::CONTENT_SECURITY_POLICY],
            "sandbox; default-src 'none'"
        );
        let bytes = to_bytes(reply.into_body(), 1024).await.unwrap();
        assert_eq!(&bytes[..], b"\x89PNG\r\n\x1a\nbody");
    }

    #[tokio::test]
    async fn control_3_an_svg_renamed_to_png_is_refused() {
        let (env, access) = setup();
        let reply =
            handle_get_artifact_file_with(env.as_ref(), &access, ID, 2, "renamed-svg.png").await;
        assert_eq!(reply.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }

    #[tokio::test]
    async fn control_4_a_file_name_holding_dot_dot_slash_is_refused() {
        let (env, access) = setup();
        // A real router, so the name arrives percent-decoded exactly as the server sees it.
        let router = Router::new().route(
            "/api/agents/artifacts/{id}/versions/{v}/files/{name}",
            get(
                move |Path((id, v, name)): Path<(String, u32, String)>| async move {
                    handle_get_artifact_file_with(env.as_ref(), &access, &id, v, &name).await
                },
            ),
        );
        for name in [
            "..%2Fsecret.png",
            "%2E%2E%2F%2E%2E%2Fsecret.png",
            "a%5Cb.png",
        ] {
            let uri = format!("/api/agents/artifacts/{ID}/versions/2/files/{name}");
            let request = Request::get(uri).body(Body::empty()).unwrap();
            let (st, body) = read_json(router.clone().oneshot(request).await.unwrap()).await;
            assert_eq!(st, StatusCode::BAD_REQUEST, "{name}");
            assert_eq!(body["error"], "Not a picture file name", "{name}");
        }
    }

    #[tokio::test]
    async fn a_reply_is_sent_once_and_the_log_holds_no_private_text() {
        let (env, access) = setup();
        let reply = handle_post_artifact_reply_with(
            env.as_ref(),
            &access,
            ID,
            2,
            reply_body("  Private answer  "),
        )
        .await;
        assert_eq!(reply.status(), StatusCode::OK);
        assert_eq!(
            env.backend.artifact_replies(),
            vec![(ID.into(), 2, "Private answer".into(), Some("b1".into()))]
        );
        let logs = env.logs.lock().unwrap().clone();
        assert_eq!(
            logs,
            vec![(
                AGENTS_ARTIFACT_REPLY.to_owned(),
                json!({ "space_id": "alpha", "version": 2 })
            )]
        );
    }

    #[tokio::test]
    async fn an_uncertain_reply_is_504_and_never_repeated() {
        let (env, access) = setup();
        // The fault fires once, so a repeat would succeed and be recorded.
        env.backend.fail_next(BackendError::Uncertain);
        let (st, body) = read_json(
            handle_post_artifact_reply_with(env.as_ref(), &access, ID, 2, reply_body("Yes")).await,
        )
        .await;
        assert_eq!(st, StatusCode::GATEWAY_TIMEOUT);
        assert_eq!(body["error"], UNCERTAIN_REPLY);
        assert!(env.backend.artifact_replies().is_empty());
        assert!(env.logs.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn bad_replies_never_reach_the_backend() {
        let (env, access) = setup();
        let long = "x".repeat(MAX_TEXT_CHARS + 1);
        for body in [Err(()), reply_body("   "), reply_body(&long)] {
            let reply = handle_post_artifact_reply_with(env.as_ref(), &access, ID, 2, body).await;
            assert_eq!(reply.status(), StatusCode::BAD_REQUEST);
        }
        let reply =
            handle_post_artifact_reply_with(env.as_ref(), &access, ID, 3, reply_body("Yes")).await;
        assert_eq!(reply.status(), StatusCode::NOT_FOUND);
        assert!(env.backend.artifact_replies().is_empty());
    }

    #[test]
    fn app_call_action_can_read_the_proof_but_not_reply_or_fetch_pictures() {
        let catalog = build_shipping_catalog().expect("shipping catalog");
        for path in [
            "/api/agents/tasks/AL-2/evidence",
            "/api/agents/artifacts/p/versions/1",
        ] {
            let (entry, _) = catalog.match_request(&Method::GET, path).expect(path);
            assert_eq!(entry.class, RouteChatClass::Read, "{path}");
            assert_eq!(entry.content, RouteContentOrigin::Outside, "{path}");
        }
        for (method, path, why) in [
            (
                Method::POST,
                "/api/agents/artifacts/p/versions/1/reply",
                BlockedReason::SelfAuthority,
            ),
            (
                Method::DELETE,
                "/api/agents/artifacts/p",
                BlockedReason::SelfAuthority,
            ),
            (
                Method::DELETE,
                "/api/agents/tasks/AL-2",
                BlockedReason::SelfAuthority,
            ),
            (
                Method::GET,
                "/api/agents/artifacts/p/versions/1/files/a.png",
                BlockedReason::InternalTransport,
            ),
        ] {
            let (entry, _) = catalog.match_request(&method, path).expect(path);
            assert_eq!(entry.class, RouteChatClass::Blocked, "{path}");
            assert_eq!(entry.blocked_because, Some(why), "{path}");
        }
    }

    #[tokio::test]
    async fn test_18_artifact_delete_respects_ask_before_switch_and_uncertain() {
        let (env, access) = setup();
        let other = AccessContext::new(Uuid::new_v4(), "art-del-other");

        // Other account gets 403.
        let (st, _) = read_json(
            handle_delete_artifact_with_device(
                env.as_ref(),
                &other,
                ID,
                Ok(DeleteAgentItemBody { confirmed: true }),
                None,
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN);
        assert!(env.backend.deleted_artifacts().is_empty());

        // Default ask_before_delete is true -> unconfirmed gets 409 confirm_first, nothing deleted.
        let (st, body) = read_json(
            handle_delete_artifact_with_device(
                env.as_ref(),
                &access,
                ID,
                Ok(DeleteAgentItemBody { confirmed: false }),
                None,
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(body["code"], "confirm_first");
        assert!(env.backend.deleted_artifacts().is_empty());

        // Uncertain -> 504 with exact spec message, never repeated.
        env.backend.fail_next(BackendError::Uncertain);
        let (st, body) = read_json(
            handle_delete_artifact_with_device(
                env.as_ref(),
                &access,
                ID,
                Ok(DeleteAgentItemBody { confirmed: true }),
                None,
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::GATEWAY_TIMEOUT);
        assert_eq!(body["error"], DELETE_UNCERTAIN_REPLY);
        assert!(env.backend.deleted_artifacts().is_empty());

        // Confirmed -> 200 and deleted.
        let (st, _) = read_json(
            handle_delete_artifact_with_device(
                env.as_ref(),
                &access,
                ID,
                Ok(DeleteAgentItemBody { confirmed: true }),
                None,
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(env.backend.deleted_artifacts(), vec![ID]);

        // Duplicate artifact id across machines -> 404, nothing deleted.
        let (st, _) = read_json(
            handle_delete_artifact_with_device(
                env.as_ref(),
                &access,
                "twice",
                Ok(DeleteAgentItemBody { confirmed: true }),
                None,
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::NOT_FOUND);
        assert_eq!(env.backend.deleted_artifacts(), vec![ID]);

        // Switch off -> unconfirmed delete succeeds (200).
        struct AskOffEnv {
            owner: Uuid,
            backend: Arc<FakeBackend>,
        }
        #[async_trait::async_trait]
        impl TaskRouteEnv for AskOffEnv {
            async fn linked_owner(
                &self,
                _access: &AccessContext,
            ) -> Result<Option<Uuid>, Response> {
                Ok(Some(self.owner))
            }
            async fn backend(&self) -> Option<Arc<dyn AgentBackend>> {
                Some(self.backend.clone())
            }
            async fn log_event(&self, _access: &AccessContext, _action: &str, _metadata: Value) {}
            async fn ask_before_delete(&self, _access: &AccessContext) -> bool {
                false
            }
        }
        let off_env = AskOffEnv {
            owner: env.owner,
            backend: env.backend.clone(),
        };
        let (st, _) = read_json(
            handle_delete_artifact_with_device(
                &off_env,
                &access,
                "page-only",
                Ok(DeleteAgentItemBody { confirmed: false }),
                None,
            )
            .await,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(env.backend.deleted_artifacts(), vec![ID, "page-only"]);
    }
}
