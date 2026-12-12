use super::{Store, MAX_DOCUMENT};
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
    Extension, Json, Router,
};
use std::sync::Arc;
use vault::AccessContext;

pub fn routes(store: Arc<Store>) -> Router {
    Router::new()
        .route("/api/chat/attachments", post(upload))
        .layer(DefaultBodyLimit::max(MAX_DOCUMENT + 64 * 1024))
        .with_state(store)
}

pub fn error(status: u16) -> Response {
    let message = match status {
        400 => "Attachment headers or body are invalid.",
        401 => "Session is missing or expired.",
        404 => "Attachment not found. Please re-attach the file.",
        413 => "Attachment is too large (5 MB for images, 10 MB for documents).",
        415 => "Attach PNG, JPEG, WebP, GIF, PDF, Word DOCX, text or JSON files. Documents must be valid and within extraction safety limits.",
        429 => "Too many unsent attachments. Send or wait before uploading more.",
        _ => "Attachment upload failed. Please try again.",
    };
    (
        StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
        Json(serde_json::json!({"error":message})),
    )
        .into_response()
}
async fn upload(
    State(store): State<Arc<Store>>,
    actor: Option<Extension<AccessContext>>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Response {
    let Some(Extension(access)) = actor else {
        return error(401);
    };
    if headers.get("content-type").and_then(|v| v.to_str().ok()) != Some("application/octet-stream")
    {
        return error(415);
    }
    let Some(mime) = headers
        .get("x-jarvis-mime-type")
        .and_then(|v| v.to_str().ok())
        .filter(|v| !v.is_empty())
    else {
        return error(400);
    };
    let Some(name) = headers
        .get("x-jarvis-file-name")
        .and_then(|v| v.to_str().ok())
        .and_then(decode_name)
    else {
        return error(400);
    };
    let mime = mime.to_owned();
    match tokio::task::spawn_blocking(move || store.save(&access, &name, &mime, &bytes)).await {
        Ok(Ok(meta)) => (
            StatusCode::CREATED,
            Json(serde_json::json!({"attachment":meta.display()})),
        )
            .into_response(),
        Ok(Err(status)) => error(status),
        Err(_) => error(500),
    }
}
fn decode_name(raw: &str) -> Option<String> {
    if raw.is_empty() {
        return None;
    }
    let mut decoded = Vec::new();
    let mut input = raw.bytes();
    while let Some(byte) = input.next() {
        decoded.push(if byte == b'%' {
            let a = (input.next()? as char).to_digit(16)?;
            let b = (input.next()? as char).to_digit(16)?;
            (a * 16 + b) as u8
        } else {
            byte
        });
    }
    String::from_utf8(decoded).ok()
}
