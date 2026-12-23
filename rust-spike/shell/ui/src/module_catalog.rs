//! Same-origin catalog API. Account identity is always supplied by the session cookie.
use gloo_net::http::Request;
use leptos::prelude::*;
use moss_module_ui::ActionFailure;
use moss_shell_contract::catalog_view::CatalogView;
use moss_shell_contract::module_management::ModulePermission;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
/// Grants that read the same become one line that carries all of their exact names.
fn merge_permissions(list: Vec<ModulePermission>) -> Vec<ModulePermission> {
    let mut merged: Vec<ModulePermission> = Vec::new();
    for permission in list {
        match merged
            .iter_mut()
            .find(|p| p.headline == permission.headline)
        {
            Some(existing) => existing.details.extend(permission.details),
            None => merged.push(permission),
        }
    }
    merged
}

/// What a package may do, one plain line each. A line opens to the exact names behind it.
#[component]
pub fn Permissions(list: Vec<ModulePermission>) -> impl IntoView {
    let list = merge_permissions(list);
    let row = |permission: ModulePermission| {
        if permission.details.is_empty() {
            return view! { <li>{permission.headline}</li> }.into_any();
        }
        let details = permission
            .details
            .into_iter()
            .map(|line| view! { <p>{line}</p> })
            .collect_view();
        view! {
            <li>
                <details class="jds-disclosure">
                    <summary>{permission.headline}</summary>
                    {details}
                </details>
            </li>
        }
        .into_any()
    };
    view! { <ul class="catalog-permissions">{list.into_iter().map(row).collect_view()}</ul> }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grants_with_the_same_wording_share_a_line_and_keep_every_name() {
        let grant = |headline: &str, detail: &str| ModulePermission {
            group: "data".into(),
            headline: headline.into(),
            details: vec![detail.into()],
        };
        let merged = merge_permissions(vec![
            grant("Work with your Moss account", "a"),
            grant("Use your chosen AI service", "b"),
            grant("Work with your Moss account", "c"),
        ]);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].details, ["a", "c"]);
    }
}
