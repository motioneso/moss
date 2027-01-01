//! Calls to the Moss server. Same origin in the browser and in the desktop window.

use gloo_net::http::Request;
use moss_shell_contract::{ChatThread, ChatThreadSummary, SendMessage, ShellView};
use serde::de::DeserializeOwned;

/// What a person reads when a request never got a usable answer.
pub(crate) fn unreachable<E>(_: E) -> String {
    "Could not reach Moss. Try again.".into()
}

/// What a person reads when Moss answered with an error it did not explain.
fn trouble(status: u16) -> String {
    format!("Moss had a problem ({status}). Try again.")
}

/// Whether a module read should be asked again: the server is busy with other panels, or it
/// has just started and its modules are not up yet.
fn try_again(path: &str, status: u16) -> bool {
    status == 429 || (status == 503 && path.starts_with("/api/m/"))
}

/// Leaves for the sign-in page once the browser is confirmed signed out. Signing in again ends
/// the old session, so a request already on its way can be refused while the browser holds, or
/// is about to hold, a good one.
pub(crate) fn signed_out() {
    wasm_bindgen_futures::spawn_local(async {
        for pause in [0, 2000] {
            wait(pause).await;
            match Request::get("/api/me").send().await {
                Ok(response) if response.status() == 401 => {}
                _ => return,
            }
        }
        if let Some(window) = web_sys::window() {
            let _ = window.location().set_href("/sign-in");
        }
    });
}

/// A read, asked again while the server is busy or still starting.
async fn read(path: &str) -> Result<gloo_net::http::Response, String> {
    let mut tries = 0;
    loop {
        let response = Request::get(path).send().await.map_err(unreachable)?;
        if !try_again(path, response.status()) || tries == 20 {
            return Ok(response);
        }
        tries += 1;
        wait(500).await;
    }
}

async fn wait(ms: i32) {
    let delay = js_sys::Promise::new(&mut |resolve, _| {
        if let Some(window) = web_sys::window() {
            let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms);
        }
    });
    let _ = wasm_bindgen_futures::JsFuture::from(delay).await;
}

async fn get<T: DeserializeOwned>(path: &str) -> Result<T, String> {
    let response = read(path).await?;
    if !response.ok() {
        if response.status() == 401 {
            signed_out();
        }
        return Err(trouble(response.status()));
    }
    response.json().await.map_err(unreachable)
}

/// GET a JSON route on the Moss server.
pub async fn get_json<T: DeserializeOwned>(path: &str) -> Result<T, String> {
    get(path).await
}

pub async fn shell() -> Result<ShellView, String> {
    get("/api/shell").await
}

/// One navigation entry offered by an installed module.
#[derive(serde::Deserialize, Clone, PartialEq)]
pub struct ModuleNav {
    pub module: String,
    pub label: String,
    pub path: String,
    pub icon: String,
}

#[derive(serde::Deserialize)]
struct ModuleNavList {
    links: Vec<ModuleNav>,
    #[serde(default)]
    bootstrapping: bool,
    #[serde(default)]
    failed: bool,
}

/// Installed modules' navigation. A failure means no module links, never a broken app.
pub async fn module_navigation() -> Vec<ModuleNav> {
    module_navigation_state().await.0
}

/// Links, and whether the first-start module install has failed.
pub async fn module_navigation_state() -> (Vec<ModuleNav>, bool) {
    // Native first setup may still be installing defaults after signup. Keep the loading
    // state until the host is ready, rather than permanently rendering an empty module list.
    for _ in 0..180 {
        let Ok(list) = get::<ModuleNavList>("/api/modules/navigation").await else {
            return (vec![], false);
        };
        if !list.bootstrapping {
            return (list.links, list.failed);
        }
        wait(1000).await;
    }
    (vec![], false)
}

/// GET a JSON route that belongs to an optional package. A 404 means the package is not
/// installed and gives `Ok(None)`. Any other failure is an error.
pub async fn get_optional<T: DeserializeOwned>(path: &str) -> Result<Option<T>, String> {
    let response = read(path).await?;
    if response.status() == 404 {
        return Ok(None);
    }
    if !response.ok() {
        if response.status() == 401 {
            signed_out();
        }
        return Err(trouble(response.status()));
    }
    response.json().await.map(Some).map_err(unreachable)
}

/// One forecast day from the Weather package.
#[derive(serde::Deserialize, Clone, PartialEq)]
pub struct WeatherDay {
    pub high: i64,
    pub low: i64,
}

/// The current reading from the Weather package.
#[derive(serde::Deserialize, Clone, PartialEq)]
pub struct WeatherToday {
    /// Today's own range, when the package has one. The forecast list starts tomorrow.
    #[serde(default)]
    pub today: Option<WeatherDay>,
    pub temp: i64,
    pub condition: String,
    pub icon: String,
    pub unit: String,
    #[serde(default)]
    pub forecast: Vec<WeatherDay>,
}

#[derive(serde::Deserialize)]
struct WeatherTodayReply {
    data: Option<WeatherToday>,
    #[serde(default)]
    unavailable: bool,
}

/// Today's weather for the signed-in person, or none when no place is known.
/// A place without a reading is an error.
pub async fn weather_today() -> Result<Option<WeatherToday>, String> {
    let reply = get::<WeatherTodayReply>("/api/m/weather/today").await?;
    if reply.unavailable {
        return Err("weather unavailable".into());
    }
    Ok(reply.data)
}

pub async fn chat_thread() -> Result<ChatThread, String> {
    get("/api/chat/thread").await
}

/// The owner's saved conversations, Main first.
pub async fn chat_threads() -> Result<Vec<ChatThreadSummary>, String> {
    get("/api/chat/threads").await
}

async fn post_thread(path: &str) -> Result<ChatThread, String> {
    let response = Request::post(path).send().await.map_err(unreachable)?;
    if response.status() == 409 {
        return Err("busy".into());
    }
    if !response.ok() {
        return Err(trouble(response.status()));
    }
    response.json().await.map_err(unreachable)
}

/// Starts a side chat and returns it as the shown conversation.
pub async fn new_side_chat() -> Result<ChatThread, String> {
    post_thread("/api/chat/threads").await
}

/// Shows one saved conversation.
pub async fn select_thread(id: &str) -> Result<ChatThread, String> {
    post_thread(&format!("/api/chat/threads/{id}/select")).await
}

/// Stops the running turn and clears any pending approval cards for it.
pub async fn stop_turn() -> Result<ChatThread, String> {
    let response = Request::post("/api/chat/stop")
        .send()
        .await
        .map_err(|_| "Could not stop the chat. Try again.".to_string())?;
    if !response.ok() {
        return Err("Could not stop the chat. Try again.".into());
    }
    response
        .json()
        .await
        .map_err(|_| "Could not read the chat state. Try again.".into())
}

/// Dismisses the active long-run or costly-job warning and keeps the job running.
pub async fn keep_going_job() -> Result<ChatThread, String> {
    let response = Request::post("/api/chat/job/keep-going")
        .send()
        .await
        .map_err(|_| "Could not update the job. Try again.".to_string())?;
    if !response.ok() {
        return Err("Could not update the job. Try again.".into());
    }
    response
        .json()
        .await
        .map_err(|_| "Could not read the chat state. Try again.".into())
}

/// Queues a follow-up message to run automatically after the current job finishes.
pub async fn queue_message(text: String) -> Result<ChatThread, String> {
    let response = Request::post("/api/chat/queue")
        .json(&SendMessage {
            text,
            ..Default::default()
        })
        .map_err(unreachable)?
        .send()
        .await
        .map_err(unreachable)?;
    if !response.ok() {
        return Err(failure(response).await);
    }
    response.json().await.map_err(unreachable)
}

/// Discards a queued follow-up message.
pub async fn discard_queued_message(id: &str) -> Result<ChatThread, String> {
    let response = Request::delete(&format!("/api/chat/queue/{id}"))
        .send()
        .await
        .map_err(unreachable)?;
    if !response.ok() {
        return Err(failure(response).await);
    }
    response.json().await.map_err(unreachable)
}

/// Steers the running job by cleanly stopping and continuing with the updated instruction.
pub async fn steer_message(text: String) -> Result<ChatThread, String> {
    let response = Request::post("/api/chat/steer")
        .json(&SendMessage {
            text,
            ..Default::default()
        })
        .map_err(unreachable)?
        .send()
        .await
        .map_err(unreachable)?;
    if !response.ok() {
        return Err(failure(response).await);
    }
    response.json().await.map_err(unreachable)
}

/// Starts a turn. The reply arrives in the thread, which the drawer polls.
pub async fn send_message(text: String, attachment_ids: Vec<String>) -> Result<ChatThread, String> {
    let response = Request::post("/api/chat/messages")
        .json(&SendMessage {
            text,
            attachment_ids,
            ..Default::default()
        })
        .map_err(unreachable)?
        .send()
        .await
        .map_err(unreachable)?;
    if response.status() == 409 {
        return Err("busy".into());
    }
    if response.status() == 503 {
        if let Ok(body) = response.json::<serde_json::Value>().await {
            if let Some(why) = body["error"].as_str() {
                return Err(format!("refused:{why}"));
            }
        }
        return Err(trouble(503));
    }
    if !response.ok() {
        return Err(trouble(response.status()));
    }
    response.json().await.map_err(unreachable)
}

/// The server's own sentence when it refuses, else a plain fallback.
async fn failure(response: gloo_net::http::Response) -> String {
    if response.status() == 401 {
        signed_out();
    }
    match response.json::<serde_json::Value>().await {
        Ok(v) => v["error"]
            .as_str()
            .unwrap_or("The server could not do that")
            .to_owned(),
        Err(_) => "The server could not do that".to_owned(),
    }
}

#[derive(serde::Deserialize, Clone, PartialEq)]
pub struct RefreshAccount {
    pub status: String,
}

#[derive(serde::Deserialize, Clone, PartialEq)]
pub struct RefreshState {
    #[serde(rename = "refreshId")]
    pub refresh_id: String,
    pub status: String,
    #[serde(default)]
    pub accounts: Vec<RefreshAccount>,
}

#[derive(serde::Deserialize)]
struct RefreshStarted {
    #[serde(rename = "refreshId")]
    refresh_id: String,
}

#[derive(serde::Deserialize)]
struct ConnectorAccount {
    #[serde(rename = "providerId")]
    provider_id: String,
    status: String,
}

#[derive(serde::Deserialize)]
struct ConnectorAccountList {
    accounts: Vec<ConnectorAccount>,
}

/// True when the signed-in person has a live Google or IMAP mail account.
/// A failure reads as false, so the control stays hidden.
pub async fn has_mail_account() -> bool {
    get::<ConnectorAccountList>("/api/connectors/accounts")
        .await
        .map(|list| {
            list.accounts.iter().any(|a| {
                a.status == "active"
                    && (a.provider_id == "google" || a.provider_id.starts_with("imap-"))
            })
        })
        .unwrap_or(false)
}

/// Starts a refresh. The same key returns the same refresh, so a second click joins it.
pub async fn start_email_refresh(key: &str) -> Result<String, String> {
    let response = Request::post("/api/connectors/email-refresh")
        .json(&serde_json::json!({ "idempotencyKey": key }))
        .map_err(unreachable)?
        .send()
        .await
        .map_err(unreachable)?;
    if !response.ok() {
        return Err(failure(response).await);
    }
    response
        .json::<RefreshStarted>()
        .await
        .map(|s| s.refresh_id)
        .map_err(unreachable)
}

pub async fn email_refresh_state(id: &str) -> Result<RefreshState, String> {
    get(&format!("/api/connectors/email-refresh/{id}")).await
}

/// The package owns shortcut settings; the shell only listens for the chosen combination.
pub async fn scratchpad_shortcut() -> Option<String> {
    get::<serde_json::Value>("/api/m/scratchpad/note")
        .await
        .ok()?
        .get("shortcut")?
        .as_str()
        .map(str::to_owned)
}

/// Answer the stored card; the server returns the authoritative thread state.
pub async fn decide_approval(
    id: &str,
    decision: moss_shell_contract::Decision,
    for_turn: bool,
) -> Result<ChatThread, String> {
    let response = Request::post(&format!("/api/chat/approvals/{id}"))
        .json(&moss_shell_contract::DecideApproval { decision, for_turn })
        .map_err(unreachable)?
        .send()
        .await
        .map_err(|_| "Could not resolve. Try again.".to_string())?;
    if matches!(response.status(), 404 | 409) {
        return Err("Approval no longer available. Ask Moss again.".into());
    }
    if !response.ok() {
        return Err("Could not resolve. Try again.".into());
    }
    response
        .json()
        .await
        .map_err(|_| "Could not read the approval result. Try again.".into())
}

/// Answer a grouped approval card with the exact approved and declined item ids.
pub async fn decide_approval_batch(
    approved_ids: Vec<String>,
    declined_ids: Vec<String>,
) -> Result<ChatThread, String> {
    let response = Request::post("/api/chat/approvals/batch")
        .json(&moss_shell_contract::DecideApprovalBatch {
            approved_ids,
            declined_ids,
        })
        .map_err(unreachable)?
        .send()
        .await
        .map_err(|_| "Could not resolve. Try again.".to_string())?;
    if matches!(response.status(), 404 | 409) {
        return Err("Approval no longer available. Ask Moss again.".into());
    }
    if !response.ok() {
        return Err("Could not resolve. Try again.".into());
    }
    response
        .json()
        .await
        .map_err(|_| "Could not read the approval result. Try again.".into())
}

/// Mutes one item the person picked from a check-in. Old code: `createHeartbeatMute` in
/// `apps/web/src/api/client-heartbeat.ts`.
pub async fn create_mute(finding_id: &str) -> Result<moss_shell_contract::MuteView, String> {
    let response = Request::post("/api/me/heartbeat/mutes")
        .json(&serde_json::json!({ "findingId": finding_id }))
        .map_err(unreachable)?
        .send()
        .await
        .map_err(unreachable)?;
    if !response.ok() {
        return Err(trouble(response.status()));
    }
    let body: serde_json::Value = response.json().await.map_err(unreachable)?;
    serde_json::from_value(body["mute"].clone()).map_err(unreachable)
}

/// Removes a mute. Old code: `deleteHeartbeatMute`.
pub async fn delete_mute(id: &str) -> Result<(), String> {
    let response = Request::delete(&format!("/api/me/heartbeat/mutes/{id}"))
        .send()
        .await
        .map_err(unreachable)?;
    if response.ok() {
        Ok(())
    } else {
        Err(trouble(response.status()))
    }
}

/// Same single-blob protocol as the old web app. No file bytes in the JSON turn request.
pub async fn upload_attachment(
    file: web_sys::File,
    name: &str,
) -> Result<moss_shell_contract::ChatAttachment, String> {
    let response = Request::post("/api/chat/attachments")
        .header("Content-Type", "application/octet-stream")
        .header("x-jarvis-mime-type", &file.type_())
        .header(
            "x-jarvis-file-name",
            &String::from(js_sys::encode_uri_component(name)),
        )
        .body(file)
        .map_err(|_| "Upload failed. Please try again.")?
        .send()
        .await
        .map_err(|_| "Upload failed. Please try again.")?;
    if !response.ok() {
        let body = response
            .json::<serde_json::Value>()
            .await
            .unwrap_or_default();
        return Err(body["error"]
            .as_str()
            .unwrap_or("Upload failed. Please try again.")
            .to_owned());
    }
    #[derive(serde::Deserialize)]
    struct Upload {
        attachment: moss_shell_contract::ChatAttachment,
    }
    response
        .json::<Upload>()
        .await
        .map(|r| r.attachment)
        .map_err(|_| "Upload failed. Please try again.".into())
}

/// Mark-read writes are never retried automatically.
pub async fn patch_notifications(path: &str) -> Result<(), String> {
    let response = Request::patch(path).send().await.map_err(unreachable)?;
    if !response.ok() {
        return Err(trouble(response.status()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::try_again;

    #[test]
    fn only_a_busy_or_starting_server_is_asked_again() {
        assert!(try_again("/api/shell", 429));
        assert!(try_again("/api/m/tasks/tasks", 503));
        assert!(!try_again("/api/agents", 503));
        assert!(!try_again("/api/m/tasks/tasks", 500));
    }
}
