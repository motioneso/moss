//! Daily work Phase 2 live updates route (`GET /api/agents/events`).
//!
//! - Linked account only (`require_linked_owner`); other accounts get `403`, unlinked gets `404`.
//! - Server-sent event stream (`text/event-stream`) with `Cache-Control: no-store`.
//! - Subscribes to `AgentBackendHolder`'s shared broadcast feed without calling `watch()` or
//!   opening extra Herdr sockets.
//! - Emits `overview`, `chat` (`{key, working, text?}`), `asks`, and `health` frames, plus a
//!   keep-alive comment every 20 seconds.
//! - Unfinished reply `text` for the browser's open chat (`?chat=<key>`) passes through
//!   `safety_core::redact::redact_text` and is never written to Postgres.
//! - Sends one full refresh when the broadcast feed reports missed (`Lagged`) changes.
//! - Re-checks the session before each frame and each 20-second comment; closes on sign-out.

use std::convert::Infallible;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, HeaderValue};
use axum::response::sse::{Event, Sse};
use axum::response::{IntoResponse, Response};
use axum::Extension;
use futures_core::Stream;
use moss_agent_backend::{
    AgentBackend, Ask, AskKind, Change, Chat, ChatKey, Overview, OwnerId, Sender,
};
use safety_core::access::AccessContext;
use safety_core::db::Database;
use safety_core::http::Platform;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::broadcast::error::{RecvError, TryRecvError};
use tokio::sync::{broadcast, mpsc};
use uuid::Uuid;

use crate::agents_routes::{
    health_json, load_overview_value, require_linked_owner, secs, AgentsApi,
};
use crate::Accounts;

/// One second under the 20-second limit, so a sign-out closes an idle stream inside it.
pub const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(19);
const MAX_DRAIN_BATCH: usize = 1_024;
const STREAM_CHANNEL_CAPACITY: usize = 32;

#[derive(Debug, Default, Deserialize)]
pub struct EventsQuery {
    #[serde(default)]
    pub chat: Option<String>,
}

/// Validates that the caller's session is still active and still owns the Herdr link.
#[async_trait::async_trait]
pub trait SessionRecheck: Send + Sync {
    async fn check(&self) -> Option<AccessContext>;
}

pub struct HttpSessionRecheck {
    pub platform: Arc<Platform>,
    pub database: Database,
    pub headers: HeaderMap,
    pub expected_owner: Uuid,
}

#[async_trait::async_trait]
impl SessionRecheck for HttpSessionRecheck {
    async fn check(&self) -> Option<AccessContext> {
        let access = safety_core::auth::resolve_access(&self.platform, &self.headers)
            .await
            .ok()?;
        if access.actor_user_id() != self.expected_owner {
            return None;
        }
        let owner = require_linked_owner(&self.database, &access).await.ok()?;
        (owner == self.expected_owner).then_some(access)
    }
}

struct MpscEventStream {
    rx: mpsc::Receiver<Result<Event, Infallible>>,
}

impl Stream for MpscEventStream {
    type Item = Result<Event, Infallible>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.rx.poll_recv(cx)
    }
}

pub async fn get_events(
    State(accounts): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
    headers: HeaderMap,
    Query(query): Query<EventsQuery>,
) -> Response {
    let api = AgentsApi::from_accounts(&accounts);
    let recheck = Arc::new(HttpSessionRecheck {
        platform: accounts.platform.clone(),
        database: api.database.clone(),
        headers,
        expected_owner: access.actor_user_id(),
    });
    handle_get_events_with(api, &access, query, recheck, KEEPALIVE_INTERVAL).await
}

pub async fn handle_get_events_with(
    api: AgentsApi,
    access: &AccessContext,
    query: EventsQuery,
    recheck: Arc<dyn SessionRecheck>,
    keepalive_interval: Duration,
) -> Response {
    let owner = match require_linked_owner(&api.database, access).await {
        Ok(id) => id,
        Err(reply) => return reply,
    };
    let open_chat = query
        .chat
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(STREAM_CHANNEL_CAPACITY);
    tokio::spawn(run_events_stream(
        api,
        owner,
        open_chat,
        recheck,
        keepalive_interval,
        tx,
    ));

    let mut response = Sse::new(MpscEventStream { rx }).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn ask_kind_word(kind: AskKind) -> &'static str {
    match kind {
        AskKind::Permission => "permission",
        AskKind::Question => "question",
        AskKind::Plan => "plan",
        AskKind::Secret => "secret",
    }
}

pub(crate) fn asks_payload(asks: &[Ask]) -> Value {
    json!({
        "asks": asks.iter().map(|a| json!({
            "id": a.id,
            "chat": a.chat.0,
            "task": a.task,
            "at": secs(a.at),
            "kind": ask_kind_word(a.kind),
            "text": a.text,
            "questions": a.questions.iter().map(|q| json!({
                "text": q.text,
                "choices": q.choices,
                "many": q.many,
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

/// Extracts and redacts the unfinished reply text of an agent chat, if any.
///
/// Only the last message counts, and only when the agent wrote it and is still working. Briefs,
/// setup text and messages waiting on the person are also unsettled.
pub(crate) fn extract_unfinished_reply(chat: &Chat) -> Option<String> {
    if !chat.working {
        return None;
    }
    let msg = chat
        .messages
        .last()
        .filter(|m| !m.settled && matches!(m.sender, Sender::Agent | Sender::Coordinator))?;
    if msg.text.is_empty() {
        return None;
    }
    Some(safety_core::redact::redact_text(&msg.text))
}

pub(crate) fn chat_frame_payload(chat: &Chat, include_text: bool) -> Value {
    if include_text {
        if let Some(text) = extract_unfinished_reply(chat) {
            return json!({
                "key": chat.key.0,
                "working": chat.working,
                "text": text,
            });
        }
    }
    json!({
        "key": chat.key.0,
        "working": chat.working,
    })
}

fn overview_has_chat(overview: &Overview, key: &str) -> bool {
    overview
        .spaces
        .iter()
        .any(|s| s.coordinator.as_ref().is_some_and(|c| c.0 == key))
        || overview
            .tasks
            .iter()
            .any(|t| t.chat.as_ref().is_some_and(|c| c.0 == key))
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct DirtyChanges {
    pub full_refresh: bool,
    pub overview: bool,
    pub health: bool,
    pub chats: Vec<ChatKey>,
}

impl DirtyChanges {
    fn record(&mut self, change: Change) {
        match change {
            Change::Overview => self.overview = true,
            Change::Health => {
                self.health = true;
                self.overview = true;
            }
            Change::Chat(key) => {
                if !self.chats.contains(&key) {
                    self.chats.push(key);
                }
            }
        }
    }
}

/// Coalesces one received broadcast notification plus any queued items currently waiting in `rx`.
/// Returns `None` only when the broadcast channel is closed and empty.
pub(crate) fn drain_changes(
    first: Result<Change, RecvError>,
    rx: &mut broadcast::Receiver<Change>,
) -> Option<DirtyChanges> {
    let mut dirty = DirtyChanges::default();
    match first {
        Ok(change) => dirty.record(change),
        Err(RecvError::Lagged(_)) => dirty.full_refresh = true,
        Err(RecvError::Closed) => return None,
    }
    for _ in 0..MAX_DRAIN_BATCH {
        match rx.try_recv() {
            Ok(change) => dirty.record(change),
            Err(TryRecvError::Lagged(_)) => dirty.full_refresh = true,
            Err(TryRecvError::Empty | TryRecvError::Closed) => break,
        }
    }
    Some(dirty)
}

async fn emit_checked_event(
    tx: &mpsc::Sender<Result<Event, Infallible>>,
    recheck: &dyn SessionRecheck,
    name: &'static str,
    payload: &Value,
) -> Option<AccessContext> {
    let access = recheck.check().await?;
    let event = Event::default().event(name).data(payload.to_string());
    tx.send(Ok(event)).await.ok()?;
    Some(access)
}

async fn emit_checked_comment(
    tx: &mpsc::Sender<Result<Event, Infallible>>,
    recheck: &dyn SessionRecheck,
) -> bool {
    if recheck.check().await.is_none() {
        return false;
    }
    let event = Event::default().comment("keep-alive");
    tx.send(Ok(event)).await.is_ok()
}

async fn load_asks_value(backend: Option<&Arc<dyn AgentBackend>>, owner: Uuid) -> Value {
    let Some(backend) = backend else {
        return asks_payload(&[]);
    };
    match backend.asks(&OwnerId(owner)).await {
        Ok(list) => asks_payload(&list),
        Err(_) => asks_payload(&[]),
    }
}

/// A chat read may wait on Herdr. The limit keeps the keep-alive and its session check on time.
const CHAT_READ_LIMIT: Duration = Duration::from_millis(500);

/// Stops the background watch rotation from dropping the chat the browser has open.
async fn keep_open(backend: Option<&Arc<dyn AgentBackend>>, owner: Uuid, open_chat: Option<&str>) {
    if let (Some(backend), Some(key)) = (backend, open_chat) {
        let _ = backend
            .keep_open(&OwnerId(owner), &ChatKey(key.to_owned()))
            .await;
    }
}

async fn send_full_refresh(
    api: &AgentsApi,
    backend: Option<&Arc<dyn AgentBackend>>,
    owner: Uuid,
    open_chat: Option<&str>,
    recheck: &dyn SessionRecheck,
    tx: &mpsc::Sender<Result<Event, Infallible>>,
) -> bool {
    let health = api.backend.health_when_linked().await;
    let Some(access) = emit_checked_event(tx, recheck, "health", &health_json(&health)).await
    else {
        return false;
    };
    let Ok(ov_val) = load_overview_value(api, &access, owner).await else {
        return false;
    };
    if emit_checked_event(tx, recheck, "overview", &ov_val)
        .await
        .is_none()
    {
        return false;
    }
    let asks_val = load_asks_value(backend, owner).await;
    if emit_checked_event(tx, recheck, "asks", &asks_val)
        .await
        .is_none()
    {
        return false;
    }
    keep_open(backend, owner, open_chat).await;
    if let (Some(backend), Some(open_key)) = (backend, open_chat) {
        if let Ok(ov) = backend.overview(&OwnerId(owner)).await {
            if overview_has_chat(&ov, open_key) {
                let owner_id = OwnerId(owner);
                let key = ChatKey(open_key.to_owned());
                let read = backend.chat(&owner_id, &key);
                if let Ok(Ok(chat)) = tokio::time::timeout(CHAT_READ_LIMIT, read).await {
                    let payload = chat_frame_payload(&chat, true);
                    if emit_checked_event(tx, recheck, "chat", &payload)
                        .await
                        .is_none()
                    {
                        return false;
                    }
                }
            }
        }
    }
    true
}

async fn run_events_stream(
    api: AgentsApi,
    owner: Uuid,
    open_chat: Option<String>,
    recheck: Arc<dyn SessionRecheck>,
    keepalive_interval: Duration,
    tx: mpsc::Sender<Result<Event, Infallible>>,
) {
    let mut gen_rx = api.backend.subscribe_generation();
    let mut current_backend = api.backend.get().await;
    let mut changes_rx = current_backend.as_ref().map(|b| b.changes());

    if !send_full_refresh(
        &api,
        current_backend.as_ref(),
        owner,
        open_chat.as_deref(),
        recheck.as_ref(),
        &tx,
    )
    .await
    {
        return;
    }

    let mut keepalive = tokio::time::interval(keepalive_interval);
    keepalive.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    keepalive.tick().await;

    loop {
        tokio::select! {
            biased;
            _ = tx.closed() => return,
            _ = keepalive.tick() => {
                if !emit_checked_comment(&tx, recheck.as_ref()).await {
                    return;
                }
                keep_open(current_backend.as_ref(), owner, open_chat.as_deref()).await;
            }
            changed = gen_rx.changed() => {
                if changed.is_err() {
                    return;
                }
                current_backend = api.backend.get().await;
                changes_rx = current_backend.as_ref().map(|b| b.changes());
                if !send_full_refresh(
                    &api,
                    current_backend.as_ref(),
                    owner,
                    open_chat.as_deref(),
                    recheck.as_ref(),
                    &tx,
                )
                .await
                {
                    return;
                }
            }
            recv = async {
                match changes_rx.as_mut() {
                    Some(rx) => rx.recv().await,
                    None => std::future::pending().await,
                }
            } => {
                let Some(rx) = changes_rx.as_mut() else {
                    continue;
                };
                let Some(dirty) = drain_changes(recv, rx) else {
                    changes_rx = None;
                    continue;
                };
                if dirty.full_refresh {
                    if !send_full_refresh(
                        &api,
                        current_backend.as_ref(),
                        owner,
                        open_chat.as_deref(),
                        recheck.as_ref(),
                        &tx,
                    )
                    .await
                    {
                        return;
                    }
                    continue;
                }
                if dirty.health {
                    let health = api.backend.health_when_linked().await;
                    if emit_checked_event(&tx, recheck.as_ref(), "health", &health_json(&health))
                        .await
                        .is_none()
                    {
                        return;
                    }
                }
                if dirty.overview || dirty.health {
                    let Some(access) = recheck.check().await else {
                        return;
                    };
                    let Ok(ov_val) = load_overview_value(&api, &access, owner).await else {
                        return;
                    };
                    if emit_checked_event(&tx, recheck.as_ref(), "overview", &ov_val)
                        .await
                        .is_none()
                    {
                        return;
                    }
                    let asks_val = load_asks_value(current_backend.as_ref(), owner).await;
                    if emit_checked_event(&tx, recheck.as_ref(), "asks", &asks_val)
                        .await
                        .is_none()
                    {
                        return;
                    }
                }
                // The browser reads only the chat it has open, so no other chat is fetched.
                let open = dirty
                    .chats
                    .iter()
                    .find(|key| open_chat.as_deref() == Some(key.0.as_str()));
                if let (Some(backend), Some(chat_key)) = (current_backend.as_ref(), open) {
                    let owner_id = OwnerId(owner);
                    let read = backend.chat(&owner_id, chat_key);
                    match tokio::time::timeout(CHAT_READ_LIMIT, read).await {
                        Ok(Ok(chat)) => {
                            let payload = chat_frame_payload(&chat, true);
                            if emit_checked_event(&tx, recheck.as_ref(), "chat", &payload)
                                .await
                                .is_none()
                            {
                                return;
                            }
                        }
                        Ok(Err(
                            moss_agent_backend::BackendError::Down
                            | moss_agent_backend::BackendError::WrongVersion(_),
                        )) if !dirty.health => {
                            let health = api.backend.health_when_linked().await;
                            let Some(access) = emit_checked_event(
                                &tx,
                                recheck.as_ref(),
                                "health",
                                &health_json(&health),
                            )
                            .await
                            else {
                                return;
                            };
                            let Ok(ov_val) = load_overview_value(&api, &access, owner).await else {
                                return;
                            };
                            if emit_checked_event(&tx, recheck.as_ref(), "overview", &ov_val)
                                .await
                                .is_none()
                            {
                                return;
                            }
                        }
                        // A slow read reports its change again when Herdr's frame arrives.
                        _ => {}
                    }
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "agents_events_gate_tests.rs"]
mod tests;
