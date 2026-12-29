//! `GET /pictures?url=`. The screen may only show pictures its own package hands it, so ESPN
//! photos, badges and logos are read here and returned as image replies.
use crate::espn::IMAGE_HOSTS;
use crate::photo::MAX_URL;
use moss_module_sdk::{Host, Response, Result, RouteRequest};
use moss_news_reader::url::Url;
use serde_json::{json, Value};

const MAX_BYTES: usize = 768 * 1024;
const CACHE_SECONDS: u32 = 86_400;

/// The address when it is an ESPN picture, else nothing. Only plain HTTPS addresses on the fixed
/// ESPN picture hosts pass.
pub fn allowed(url: &str) -> Option<String> {
    if url.len() > MAX_URL {
        return None;
    }
    let parsed = Url::parse(url)?;
    let host = parsed.hostname.to_lowercase();
    (parsed.https
        && parsed.username.is_empty()
        && parsed.password.is_empty()
        && IMAGE_HOSTS.contains(&host.as_str()))
    .then_some(parsed.href)
}

/// The picture type its first bytes show, read from the base64 text. SVG is left out because it
/// can carry a script.
fn kind(base64: &str) -> Option<&'static str> {
    if base64.starts_with("/9j/") {
        Some("image/jpeg")
    } else if base64.starts_with("iVBORw0KGgo") {
        Some("image/png")
    } else if base64.starts_with("R0lGOD") {
        Some("image/gif")
    } else if base64.starts_with("UklGR") && base64.get(11..16) == Some("XRUJQ") {
        Some("image/webp")
    } else {
        None
    }
}

pub fn picture<H: Host + ?Sized>(host: &H, request: &RouteRequest) -> Result<Response> {
    let asked = request
        .query
        .get("url")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let Some(url) = allowed(asked) else {
        return Ok(Response::new(
            404,
            json!({"error": "Sports picture not found"}),
        ));
    };
    let answer = host.call(
        "fetch",
        "get",
        "public-web",
        json!({
            "url": url,
            "accept": "image/*",
            "encoding": "base64",
            "maxBytes": MAX_BYTES,
            "rejectOversizedResponses": true,
            "timeoutMs": 10_000,
            "allowedHosts": IMAGE_HOSTS,
        }),
    );
    let body = answer
        .ok()
        .filter(|a| a["ok"] == true && a["status"] == 200)
        .and_then(|a| a["body"].as_str().map(str::to_owned));
    match body.and_then(|b| kind(&b).map(|k| (k, b))) {
        Some((kind, body)) => Ok(Response::image(kind, body, CACHE_SECONDS)),
        None => Ok(Response::new(
            502,
            json!({"error": "Sports picture is unavailable"}),
        )),
    }
}
