//! Same-origin catalog API. Account identity is always supplied by the session cookie.
use gloo_net::http::Request;
use moss_module_ui::ActionFailure;
use moss_shell_contract::catalog_view::CatalogView;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
/// Who a module comes from. The registry is named only when it is not the publisher.
pub fn maker(publisher: &str, registry: &str) -> String {
    let named = |name: &str| {
        let mut letters = name.chars();
        letters.next().map_or_else(String::new, |first| {
            first.to_uppercase().chain(letters).collect::<String>()
        })
    };
    if publisher.is_empty() || publisher.eq_ignore_ascii_case(registry) {
        named(registry)
    } else if registry.is_empty() {
        named(publisher)
    } else {
        format!("{} · {}", named(publisher), named(registry))
    }
}

pub async fn read() -> Result<CatalogView, String> {
    let response = Request::get("/api/modules/catalog-view")
        .send()
        .await
        .map_err(|_| "Connection unavailable")?;
    if !response.ok() {
        return Err(response
            .json::<Value>()
            .await
            .ok()
            .and_then(|v| v["error"].as_str().map(str::to_owned))
            .unwrap_or_else(|| "Modules could not be loaded".into()));
    }
    response
        .json()
        .await
        .map_err(|_| "Reply could not be read".into())
}
/// Posts a long-running operation (install, update, lifecycle) with no time limit.
pub async fn post<T: DeserializeOwned>(path: &str, body: Value) -> Result<T, String> {
    request(path, body, None)
        .await
        .map_err(|failure| match failure {
            ActionFailure::Refused(message) => message,
            ActionFailure::Unconfirmed => "Connection unavailable".into(),
        })
}

/// How long a quick change may take before the screen stops waiting and says it couldn't confirm.
const SEND_TIMEOUT_MS: u32 = 15_000;

/// Posts a change. A refusal carries the server's reason; no answer at all, or an answer
/// that cannot be read, is `Unconfirmed` because the change may still have happened.
pub async fn send<T: DeserializeOwned>(path: &str, body: Value) -> Result<T, ActionFailure> {
    request(path, body, Some(SEND_TIMEOUT_MS)).await
}

async fn request<T: DeserializeOwned>(
    path: &str,
    body: Value,
    timeout_ms: Option<u32>,
) -> Result<T, ActionFailure> {
    let signal = timeout_ms.map(web_sys::AbortSignal::timeout_with_u32);
    let response = Request::post(path)
        .abort_signal(signal.as_ref())
        .json(&body)
        .map_err(|_| ActionFailure::Refused("Choice could not be saved".into()))?
        .send()
        .await
        .map_err(|_| ActionFailure::Unconfirmed)?;
    if !response.ok() {
        return Err(ActionFailure::Refused(
            response
                .json::<Value>()
                .await
                .ok()
                .and_then(|v| v["error"].as_str().map(str::to_owned))
                .unwrap_or("Choice could not be saved".into()),
        ));
    }
    response
        .json()
        .await
        .map_err(|_| ActionFailure::Unconfirmed)
}
pub async fn switch(module: &str, server: bool, enabled: bool) -> Result<(), ActionFailure> {
    send::<Value>(
        &format!(
            "/api/modules/{module}/{}-switch",
            if server { "server" } else { "account" }
        ),
        json!({"enabled":enabled}),
    )
    .await
    .map(|_| ())
}
pub fn query(name: &str) -> Option<String> {
    let search = web_sys::window()?.location().search().ok()?;
    search.trim_start_matches('?').split('&').find_map(|part| {
        let (key, value) = part.split_once('=')?;
        (key == name)
            .then(|| {
                js_sys::decode_uri_component(value)
                    .ok()
                    .and_then(|s| s.as_string())
            })
            .flatten()
    })
}
pub fn detail_url(id: &str, source: &str) -> String {
    format!(
        "/settings/modules?module={}&source={}",
        js_sys::encode_uri_component(id),
        js_sys::encode_uri_component(source)
    )
}
