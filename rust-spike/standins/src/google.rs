//! A fake Google: OAuth token endpoint, Gmail and Calendar, served over plain HTTP on loopback.
//!
//! Point the code under test at `base_url()` instead of Google's hosts. Error bodies come
//! from the fixtures and match what Google sends.

use crate::fixtures::{self as fx, fill};
use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Router,
};
use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine,
};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    net::SocketAddr,
    sync::{Arc, Mutex},
};

pub struct GoogleConfig {
    pub client_id: String,
    pub client_secret: String,
    pub email: String,
}

impl Default for GoogleConfig {
    fn default() -> Self {
        Self {
            client_id: "fake-client-id.apps.example.com".into(),
            client_secret: "fake-client-secret".into(),
            email: "bob@example.com".into(),
        }
    }
}

struct GMessage {
    id: String,
    thread_id: String,
    labels: Vec<String>,
    raw: String,
    internal_ms: u64,
}

enum Change {
    Added(String),
    Deleted(String),
    LabelsAdded(String, Vec<String>),
    LabelsRemoved(String, Vec<String>),
}

struct State_ {
    cfg: GoogleConfig,
    codes: HashSet<String>,
    refresh_tokens: HashMap<String, bool>, // token -> revoked
    access_tokens: HashMap<String, bool>,  // token -> valid
    // Access token -> the sign-in (refresh token) it belongs to. The one-account stand-in
    // uses this to let events.get tell two connected accounts apart, as real Google would.
    token_families: HashMap<String, String>,
    // Authorization code -> the refresh token it was exchanged for.
    code_refresh: HashMap<String, String>,
    // Event id -> the sign-in that created it. Absent means visible to every account.
    event_owners: HashMap<String, String>,
    counter: u64,
    messages: Vec<GMessage>,
    changes: Vec<(u64, Change)>,
    history_id: u64,
    oldest_history_id: u64,
    sent: Vec<String>,
    // Thread id of every sent message, in send order.
    sent_threads: Vec<String>,
    // User-made labels as (id, name).
    labels: Vec<(String, String)>,
    // Message ids named by refused permanent deletes.
    refused_deletes: Vec<String>,
    drafts: Vec<(String, Option<String>)>,
    events: Vec<Value>,
    deleted_events: HashSet<String>,
    rate_limit_left: u32,
    token_scope: Option<String>,
    next_token_error: Option<(u16, String)>,
    requests: Vec<String>,
    // "METHOD eventId sendUpdates" for every event write; the value is empty when the call sent none.
    send_updates: Vec<String>,
}

type Shared = Arc<Mutex<State_>>;

pub struct GoogleStandIn {
    pub addr: SocketAddr,
    state: Shared,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for GoogleStandIn {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl GoogleStandIn {
    pub async fn start(cfg: GoogleConfig) -> Self {
        let state: Shared = Arc::new(Mutex::new(State_ {
            cfg,
            codes: HashSet::new(),
            refresh_tokens: HashMap::new(),
            access_tokens: HashMap::new(),
            token_families: HashMap::new(),
            code_refresh: HashMap::new(),
            event_owners: HashMap::new(),
            counter: 0,
            messages: vec![],
            changes: vec![],
            history_id: 4821,
            oldest_history_id: 4821,
            sent: vec![],
            sent_threads: vec![],
            labels: vec![],
            refused_deletes: vec![],
            drafts: vec![],
            events: vec![],
            deleted_events: HashSet::new(),
            rate_limit_left: 0,
            token_scope: None,
            next_token_error: None,
            requests: vec![],
            send_updates: vec![],
        }));
        let app = Router::new()
            .route("/token", post(token))
            .route("/gmail/v1/users/me/profile", get(profile))
            .route("/gmail/v1/users/me/messages", get(list_messages))
            .route("/gmail/v1/users/me/messages/send", post(send))
            .route("/gmail/v1/users/me/drafts", post(create_draft))
            .route(
                "/gmail/v1/users/me/labels",
                get(list_labels).post(create_label),
            )
            .route(
                "/gmail/v1/users/me/messages/batchModify",
                post(batch_modify),
            )
            .route(
                "/gmail/v1/users/me/messages/batchDelete",
                post(batch_delete),
            )
            .route(
                "/gmail/v1/users/me/messages/{id}/modify",
                post(modify_message),
            )
            .route(
                "/gmail/v1/users/me/messages/{id}/trash",
                post(trash_message),
            )
            .route("/calendar/v3/freeBusy", post(free_busy))
            .route(
                "/gmail/v1/users/me/messages/{id}",
                get(get_message).delete(delete_message),
            )
            .route("/gmail/v1/users/me/history", get(history))
            .route("/calendar/v3/users/me/calendarList", get(calendar_list))
            .route(
                "/calendar/v3/calendars/{cal}/events",
                get(list_events).post(insert_event),
            )
            .route(
                "/calendar/v3/calendars/{cal}/events/{id}",
                get(get_event).delete(delete_event).patch(patch_event),
            )
            .with_state(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind google");
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        Self { addr, state, task }
    }

    pub fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }

    pub fn token_url(&self) -> String {
        format!("{}/token", self.base_url())
    }

    fn with<R>(&self, f: impl FnOnce(&mut State_) -> R) -> R {
        f(&mut self.state.lock().unwrap())
    }

    /// Registers an authorization code that the token endpoint will accept once.
    pub fn issue_code(&self, code: &str) {
        self.with(|s| {
            s.codes.insert(code.into());
        })
    }

    /// Makes a refresh token answer like a revoked grant.
    pub fn revoke_refresh_token(&self, token: &str) {
        self.with(|s| {
            s.refresh_tokens.insert(token.into(), true);
        })
    }

    /// Revokes the sign-in that the authorization code produced: its refresh token answers as
    /// revoked and every access token of that sign-in answers 401. Other sign-ins keep working.
    pub fn revoke_grant_of_code(&self, code: &str) {
        self.with(|s| {
            let Some(refresh) = s.code_refresh.get(code).cloned() else {
                return;
            };
            s.refresh_tokens.insert(refresh.clone(), true);
            let stale: Vec<String> = s
                .token_families
                .iter()
                .filter(|(_, f)| **f == refresh)
                .map(|(a, _)| a.clone())
                .collect();
            for access in stale {
                s.access_tokens.insert(access, false);
            }
        })
    }

    /// Makes an access token answer 401, as after expiry.
    pub fn expire_access_token(&self, token: &str) {
        self.with(|s| {
            s.access_tokens.insert(token.into(), false);
        })
    }

    /// Makes the next `n` API calls answer 429 with a Retry-After header.
    pub fn rate_limit_next(&self, n: u32) {
        self.with(|s| s.rate_limit_left = n)
    }

    /// Overrides the `scope` string returned by `/token` (or resets to the default fixture when `None`).
    pub fn set_token_scope(&self, scope: Option<&str>) {
        self.with(|s| s.token_scope = scope.map(String::from))
    }

    /// Makes the next `/token` request fail with the given HTTP status and OAuth error code.
    pub fn fail_next_token(&self, status: u16, error: &str) {
        self.with(|s| s.next_token_error = Some((status, error.into())))
    }

    /// Adds a message (raw RFC 822 text) to the mailbox and returns its Gmail id.
    pub fn add_message(&self, raw: &str, labels: &[&str]) -> String {
        self.with(|s| {
            s.counter += 1;
            let id = format!("18c3f2a1b4d5e{:03x}", 0x6f7 + s.counter);
            let labels: Vec<String> = labels.iter().map(|l| l.to_string()).collect();
            s.history_id += 1;
            let hid = s.history_id;
            s.changes.push((hid, Change::Added(id.clone())));
            s.messages.push(GMessage {
                id: id.clone(),
                thread_id: id.clone(),
                labels,
                raw: raw.into(),
                internal_ms: 1_772_442_900_000 + s.counter * 60_000,
            });
            id
        })
    }

    pub fn delete_message(&self, id: &str) {
        self.with(|s| {
            s.messages.retain(|m| m.id != id);
            s.history_id += 1;
            let hid = s.history_id;
            s.changes.push((hid, Change::Deleted(id.into())));
        })
    }

    pub fn add_label(&self, id: &str, label: &str) {
        self.with(|s| {
            if let Some(m) = s.messages.iter_mut().find(|m| m.id == id) {
                m.labels.push(label.into());
            }
            s.history_id += 1;
            let hid = s.history_id;
            s.changes
                .push((hid, Change::LabelsAdded(id.into(), vec![label.into()])));
        })
    }

    /// Makes history older than the current point answer 404, like Google after about a week.
    pub fn expire_history(&self) {
        self.with(|s| s.oldest_history_id = s.history_id + 1)
    }

    pub fn history_id(&self) -> u64 {
        self.with(|s| s.history_id)
    }

    /// Messages sent through the send endpoint, as decoded RFC 822 text.
    pub fn sent(&self) -> Vec<String> {
        self.with(|s| s.sent.clone())
    }

    /// Thread id of every sent message, in send order.
    pub fn sent_thread_ids(&self) -> Vec<String> {
        self.with(|s| s.sent_threads.clone())
    }

    /// Message ids named by permanent deletes the stand-in refused, in call order.
    pub fn refused_deletes(&self) -> Vec<String> {
        self.with(|s| s.refused_deletes.clone())
    }

    /// Current label ids of a message, or `None` when it does not exist.
    pub fn labels_of(&self, id: &str) -> Option<Vec<String>> {
        self.with(|s| {
            s.messages
                .iter()
                .find(|m| m.id == id)
                .map(|m| m.labels.clone())
        })
    }

    /// Drafts saved through the drafts endpoint, as decoded RFC 822 text with the thread id sent.
    pub fn drafts(&self) -> Vec<(String, Option<String>)> {
        self.with(|s| s.drafts.clone())
    }

    /// Adds a calendar event directly, as if made in Google's own calendar.
    pub fn add_event(&self, summary: &str, start: &str, end: &str) -> String {
        self.with(|s| {
            s.counter += 1;
            let mut ev: Value = serde_json::from_str(fx::CALENDAR_EVENT).unwrap();
            let id = format!("fakeevent{:04}", s.counter);
            ev["id"] = json!(id);
            ev["iCalUID"] = json!(format!("{id}@google.com"));
            ev["creator"]["email"] = json!(s.cfg.email);
            ev["organizer"]["email"] = json!(s.cfg.email);
            ev["summary"] = json!(summary);
            ev["start"] = json!({"dateTime":start});
            ev["end"] = json!({"dateTime":end});
            s.events.push(ev);
            id
        })
    }

    /// Removes the first event with this title, as if deleted in Google's own calendar.
    pub fn remove_event_titled(&self, summary: &str) {
        self.with(|s| {
            if let Some(at) = s.events.iter().position(|e| e["summary"] == summary) {
                let id = s.events[at]["id"].as_str().unwrap_or("").to_string();
                s.events.remove(at);
                s.deleted_events.insert(id);
            }
        })
    }

    pub fn events(&self) -> Vec<Value> {
        self.with(|s| s.events.clone())
    }

    /// Adds an event someone else organises, with this account as a guest answering `my_status`
    /// (such as "needsAction"), plus the other guests as `(email, responseStatus)` pairs.
    pub fn add_guest_event(
        &self,
        summary: &str,
        start: &str,
        end: &str,
        organizer: &str,
        my_status: &str,
        others: &[(&str, &str)],
    ) -> String {
        let id = self.add_event(summary, start, end);
        self.with(|s| {
            let me = s.cfg.email.clone();
            let ev = s
                .events
                .iter_mut()
                .find(|e| e["id"] == id.as_str())
                .unwrap();
            ev["creator"] = json!({"email": organizer});
            ev["organizer"] = json!({"email": organizer});
            let mut guests = vec![
                json!({"email": organizer, "organizer": true, "responseStatus": "accepted"}),
                json!({"email": me, "self": true, "responseStatus": my_status}),
            ];
            guests.extend(
                others
                    .iter()
                    .map(|(e, st)| json!({"email": e, "responseStatus": st})),
            );
            ev["attendees"] = Value::Array(guests);
        });
        id
    }

    /// The `sendUpdates` value of every event write, as "METHOD eventId value". The value is
    /// empty when the call did not send one.
    pub fn send_updates(&self) -> Vec<String> {
        self.with(|s| s.send_updates.clone())
    }

    /// "METHOD /path" for every API call, including refused ones.
    pub fn requests(&self) -> Vec<String> {
        self.with(|s| s.requests.clone())
    }
}

fn json_response(status: u16, body: String) -> Response {
    (
        StatusCode::from_u16(status).unwrap(),
        [(header::CONTENT_TYPE, "application/json; charset=UTF-8")],
        body,
    )
        .into_response()
}

fn api_error(status: u16, body: &str, extra: &[(&'static str, &str)]) -> Response {
    let mut r = json_response(status, body.to_string());
    for (k, v) in extra {
        r.headers_mut().insert(*k, v.parse().unwrap());
    }
    r
}

/// Applies the rate limit and the bearer check shared by every API route.
#[allow(
    clippy::result_large_err,
    reason = "Return the stand-in's HTTP refusal unchanged"
)]
fn guard(st: &Shared, method: &str, path: &str, headers: &HeaderMap) -> Result<(), Response> {
    let mut s = st.lock().unwrap();
    s.requests.push(format!("{method} {path}"));
    if s.rate_limit_left > 0 {
        s.rate_limit_left -= 1;
        return Err(api_error(429, fx::ERROR_429, &[("retry-after", "7")]));
    }
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    match token {
        Some(t) if s.access_tokens.get(t) == Some(&true) => Ok(()),
        _ => Err(api_error(
            401,
            fx::ERROR_401,
            &[(
                "www-authenticate",
                "Bearer realm=\"https://accounts.google.com/\", error=invalid_token",
            )],
        )),
    }
}

macro_rules! guarded {
    ($st:expr, $m:expr, $p:expr, $h:expr) => {
        if let Err(r) = guard(&$st, $m, $p, &$h) {
            return r;
        }
    };
}

// ---- OAuth token endpoint ----

async fn token(State(st): State<Shared>, body: Bytes) -> Response {
    let form: HashMap<String, String> = String::from_utf8_lossy(&body)
        .split('&')
        .filter_map(|kv| kv.split_once('='))
        .map(|(k, v)| (url_decode(k), url_decode(v)))
        .collect();
    let mut s = st.lock().unwrap();
    if let Some((status, error)) = s.next_token_error.take() {
        return json_response(
            status,
            json!({"error": error, "error_description": "Simulated refusal"}).to_string(),
        );
    }
    let get = |k: &str| form.get(k).cloned().unwrap_or_default();
    if get("client_id") != s.cfg.client_id || get("client_secret") != s.cfg.client_secret {
        return api_error(
            401,
            fx::ERROR_TOKEN_BAD_CLIENT,
            &[(
                "www-authenticate",
                "Bearer realm=\"https://accounts.google.com/\"",
            )],
        );
    }
    match get("grant_type").as_str() {
        "authorization_code" => {
            let code = get("code");
            if !s.codes.remove(&code) {
                return json_response(400, fx::ERROR_TOKEN_BAD_CODE.into());
            }
            s.counter += 1;
            let (access, refresh) = (
                format!("ya29.fake-access-{}", s.counter),
                format!("1//fake-refresh-{}", s.counter),
            );
            s.access_tokens.insert(access.clone(), true);
            s.refresh_tokens.insert(refresh.clone(), false);
            s.token_families.insert(access.clone(), refresh.clone());
            s.code_refresh.insert(code, refresh.clone());
            let mut body: Value = serde_json::from_str(&fill(
                fx::TOKEN_AUTHORIZATION_CODE,
                &[("ACCESS_TOKEN", &access), ("REFRESH_TOKEN", &refresh)],
            ))
            .unwrap();
            if let Some(scope) = &s.token_scope {
                body["scope"] = json!(scope);
            }
            json_response(200, body.to_string())
        }
        "refresh_token" => match s.refresh_tokens.get(&get("refresh_token")) {
            Some(false) => {
                s.counter += 1;
                let access = format!("ya29.fake-access-{}", s.counter);
                s.access_tokens.insert(access.clone(), true);
                s.token_families
                    .insert(access.clone(), get("refresh_token"));
                let mut body: Value =
                    serde_json::from_str(&fill(fx::TOKEN_REFRESH, &[("ACCESS_TOKEN", &access)]))
                        .unwrap();
                if let Some(scope) = &s.token_scope {
                    body["scope"] = json!(scope);
                }
                json_response(200, body.to_string())
            }
            Some(true) => json_response(400, fx::ERROR_TOKEN_REVOKED.into()),
            None => json_response(400, fx::ERROR_TOKEN_BAD_CODE.into()),
        },
        other => json_response(
            400,
            fill(fx::ERROR_UNSUPPORTED_GRANT, &[("GRANT_TYPE", other)]),
        ),
    }
}

fn url_decode(s: &str) -> String {
    let b = s.replace('+', " ").into_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) =
                u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16)
            {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ---- Gmail ----

async fn profile(State(st): State<Shared>, h: HeaderMap) -> Response {
    guarded!(st, "GET", "/gmail/v1/users/me/profile", h);
    let s = st.lock().unwrap();
    json_response(
        200,
        json!({"emailAddress": s.cfg.email, "messagesTotal": s.messages.len(), "threadsTotal": s.messages.len(), "historyId": s.history_id.to_string()}).to_string(),
    )
}

async fn list_messages(
    State(st): State<Shared>,
    h: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    guarded!(st, "GET", "/gmail/v1/users/me/messages", h);
    let s = st.lock().unwrap();
    let max: usize = q
        .get("maxResults")
        .and_then(|v| v.parse().ok())
        .unwrap_or(100);
    let start: usize = q.get("pageToken").and_then(|v| v.parse().ok()).unwrap_or(0);
    let label = q.get("labelIds");
    // Newest first, like Gmail.
    let all: Vec<&GMessage> = s
        .messages
        .iter()
        .rev()
        .filter(|m| label.is_none_or(|l| m.labels.contains(l)))
        .collect();
    let page: Vec<Value> = all
        .iter()
        .skip(start)
        .take(max)
        .map(|m| json!({"id": m.id, "threadId": m.thread_id}))
        .collect();
    let mut body = json!({"resultSizeEstimate": all.len()});
    if !page.is_empty() {
        body["messages"] = Value::Array(page);
    }
    if start + max < all.len() {
        body["nextPageToken"] = json!((start + max).to_string());
    }
    json_response(200, body.to_string())
}

async fn get_message(
    State(st): State<Shared>,
    h: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    guarded!(st, "GET", "/gmail/v1/users/me/messages/{id}", h);
    let s = st.lock().unwrap();
    let Some(m) = s.messages.iter().find(|m| m.id == id) else {
        return json_response(404, fx::ERROR_404.into());
    };
    let format = q.get("format").map(String::as_str).unwrap_or("full");
    json_response(200, message_json(m, format, s.history_id).to_string())
}

fn message_json(m: &GMessage, format: &str, history_id: u64) -> Value {
    let (head, body) = m.raw.split_once("\r\n\r\n").unwrap_or((m.raw.as_str(), ""));
    let mut headers: Vec<(String, String)> = Vec::new();
    for l in head.split("\r\n") {
        if l.starts_with([' ', '\t']) {
            if let Some(last) = headers.last_mut() {
                last.1 += &format!(" {}", l.trim());
            }
        } else if let Some((k, v)) = l.split_once(':') {
            headers.push((k.trim().into(), v.trim().into()));
        }
    }
    let ctype = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
        .map(|(_, v)| v.clone())
        .unwrap_or_else(|| "text/plain".into());
    let header_json: Vec<Value> = headers
        .iter()
        .map(|(k, v)| json!({"name": k, "value": v}))
        .collect();
    let text_body = if ctype.starts_with("multipart/") {
        first_text_part(&ctype, body)
    } else {
        body.to_string()
    };
    let snippet: String = text_body
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(100)
        .collect();
    let mut out = json!({
        "id": m.id, "threadId": m.thread_id, "labelIds": m.labels,
        "snippet": snippet, "sizeEstimate": m.raw.len(),
        "historyId": history_id.to_string(), "internalDate": m.internal_ms.to_string(),
    });
    match format {
        "minimal" => {}
        "raw" => out["raw"] = json!(URL_SAFE_NO_PAD.encode(&m.raw)),
        "metadata" => {
            out["payload"] = json!({"partId": "", "mimeType": mime_of(&ctype), "filename": "", "headers": header_json});
        }
        _ => {
            let mut payload = json!({"partId": "", "mimeType": mime_of(&ctype), "filename": "", "headers": header_json});
            if ctype.starts_with("multipart/") {
                let parts: Vec<Value> = split_parts(&ctype, body)
                    .iter()
                    .enumerate()
                    .map(|(i, (pt, pb))| {
                        json!({"partId": i.to_string(), "mimeType": mime_of(pt), "filename": "",
                          "headers": [{"name": "Content-Type", "value": pt}],
                          "body": {"size": pb.len(), "data": URL_SAFE_NO_PAD.encode(pb)}})
                    })
                    .collect();
                payload["body"] = json!({"size": 0});
                payload["parts"] = Value::Array(parts);
            } else {
                payload["body"] = json!({"size": body.len(), "data": URL_SAFE_NO_PAD.encode(body)});
            }
            out["payload"] = payload;
        }
    }
    out
}

fn mime_of(content_type: &str) -> String {
    content_type
        .split(';')
        .next()
        .unwrap_or("text/plain")
        .trim()
        .to_string()
}

fn split_parts(ctype: &str, body: &str) -> Vec<(String, String)> {
    let Some(boundary) = ctype
        .split("boundary=")
        .nth(1)
        .map(|b| b.trim_matches(['"', ' ', ';']))
    else {
        return vec![];
    };
    let marker = format!("--{boundary}");
    body.split(&marker)
        .skip(1)
        .filter(|p| !p.starts_with("--"))
        .filter_map(|p| {
            let p = p.trim_start_matches("\r\n");
            let (ph, pb) = p.split_once("\r\n\r\n")?;
            let ct = ph
                .lines()
                .find_map(|l| l.strip_prefix("Content-Type: "))?
                .to_string();
            Some((ct, pb.trim_end_matches("\r\n").to_string()))
        })
        .collect()
}

fn first_text_part(ctype: &str, body: &str) -> String {
    split_parts(ctype, body)
        .into_iter()
        .find(|(c, _)| c.starts_with("text/plain"))
        .map(|(_, b)| b)
        .unwrap_or_default()
}

async fn history(
    State(st): State<Shared>,
    h: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    guarded!(st, "GET", "/gmail/v1/users/me/history", h);
    let s = st.lock().unwrap();
    let Some(start) = q.get("startHistoryId").and_then(|v| v.parse::<u64>().ok()) else {
        return api_error(400, fx::ERROR_400_INVALID_RAW, &[]);
    };
    if start < s.oldest_history_id {
        return json_response(404, fx::ERROR_404.into());
    }
    let mut records: Vec<Value> = Vec::new();
    for (hid, change) in s.changes.iter().filter(|(hid, _)| *hid > start) {
        let msg_ref = |id: &str| {
            let labels = s
                .messages
                .iter()
                .find(|m| m.id == id)
                .map(|m| m.labels.clone())
                .unwrap_or_default();
            json!({"id": id, "threadId": id, "labelIds": labels})
        };
        let rec = match change {
            Change::Added(id) => {
                json!({"id": hid.to_string(), "messages": [{"id": id, "threadId": id}], "messagesAdded": [{"message": msg_ref(id)}]})
            }
            Change::Deleted(id) => {
                json!({"id": hid.to_string(), "messages": [{"id": id, "threadId": id}], "messagesDeleted": [{"message": {"id": id, "threadId": id}}]})
            }
            Change::LabelsAdded(id, l) => {
                json!({"id": hid.to_string(), "messages": [{"id": id, "threadId": id}], "labelsAdded": [{"message": msg_ref(id), "labelIds": l}]})
            }
            Change::LabelsRemoved(id, l) => {
                json!({"id": hid.to_string(), "messages": [{"id": id, "threadId": id}], "labelsRemoved": [{"message": msg_ref(id), "labelIds": l}]})
            }
        };
        records.push(rec);
    }
    let mut body = json!({"historyId": s.history_id.to_string()});
    if !records.is_empty() {
        body["history"] = Value::Array(records);
    }
    json_response(200, body.to_string())
}

async fn send(State(st): State<Shared>, h: HeaderMap, body: Bytes) -> Response {
    guarded!(st, "POST", "/gmail/v1/users/me/messages/send", h);
    let parsed: Option<Value> = serde_json::from_slice(&body).ok();
    let raw = parsed
        .as_ref()
        .and_then(|v| v.get("raw")?.as_str())
        .and_then(|r| {
            URL_SAFE_NO_PAD
                .decode(r.trim_end_matches('='))
                .ok()
                .or_else(|| STANDARD.decode(r).ok())
        })
        .and_then(|b| String::from_utf8(b).ok());
    let Some(raw) = raw else {
        return json_response(400, fx::ERROR_400_INVALID_RAW.into());
    };
    let thread = parsed
        .as_ref()
        .and_then(|v| v.get("threadId")?.as_str().map(String::from));
    let mut s = st.lock().unwrap();
    s.counter += 1;
    let id = format!("18c3f2a1b4d5e{:03x}", 0x6f7 + s.counter);
    let thread = thread.unwrap_or_else(|| id.clone());
    s.history_id += 1;
    let hid = s.history_id;
    s.changes.push((hid, Change::Added(id.clone())));
    let internal_ms = 1_772_442_900_000 + s.counter * 60_000;
    s.messages.push(GMessage {
        id: id.clone(),
        thread_id: thread.clone(),
        labels: vec!["SENT".into()],
        raw: raw.clone(),
        internal_ms,
    });
    s.sent.push(raw);
    s.sent_threads.push(thread.clone());
    json_response(
        200,
        json!({"id": id, "threadId": thread, "labelIds": ["SENT"]}).to_string(),
    )
}

const SYSTEM_LABELS: &[&str] = &[
    "INBOX",
    "SENT",
    "DRAFT",
    "TRASH",
    "SPAM",
    "UNREAD",
    "STARRED",
    "IMPORTANT",
];

/// Applies label changes to one message and records them for history. Returns false when the
/// message does not exist.
fn apply_labels(s: &mut State_, id: &str, add: &[String], remove: &[String]) -> bool {
    let Some(m) = s.messages.iter_mut().find(|m| m.id == id) else {
        return false;
    };
    let added: Vec<String> = add
        .iter()
        .filter(|l| !m.labels.contains(l))
        .cloned()
        .collect();
    let removed: Vec<String> = remove
        .iter()
        .filter(|l| m.labels.contains(l))
        .cloned()
        .collect();
    m.labels.retain(|l| !removed.contains(l));
    m.labels.extend(added.iter().cloned());
    if !added.is_empty() {
        s.history_id += 1;
        let hid = s.history_id;
        s.changes.push((hid, Change::LabelsAdded(id.into(), added)));
    }
    if !removed.is_empty() {
        s.history_id += 1;
        let hid = s.history_id;
        s.changes
            .push((hid, Change::LabelsRemoved(id.into(), removed)));
    }
    true
}

fn string_list(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

async fn modify_message(
    State(st): State<Shared>,
    h: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    guarded!(st, "POST", "/gmail/v1/users/me/messages/{id}/modify", h);
    let input: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let (add, remove) = (
        string_list(&input, "addLabelIds"),
        string_list(&input, "removeLabelIds"),
    );
    let mut s = st.lock().unwrap();
    if !apply_labels(&mut s, &id, &add, &remove) {
        return json_response(404, fx::ERROR_404.into());
    }
    let m = s.messages.iter().find(|m| m.id == id).unwrap();
    json_response(
        200,
        json!({"id": m.id, "threadId": m.thread_id, "labelIds": m.labels}).to_string(),
    )
}

async fn batch_modify(State(st): State<Shared>, h: HeaderMap, body: Bytes) -> Response {
    guarded!(st, "POST", "/gmail/v1/users/me/messages/batchModify", h);
    let input: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let ids = string_list(&input, "ids");
    if ids.is_empty() {
        return api_error(400, fx::ERROR_400_INVALID_RAW, &[]);
    }
    let (add, remove) = (
        string_list(&input, "addLabelIds"),
        string_list(&input, "removeLabelIds"),
    );
    let mut s = st.lock().unwrap();
    for id in &ids {
        apply_labels(&mut s, id, &add, &remove);
    }
    // Google answers an empty body with 200.
    json_response(200, String::new())
}

async fn trash_message(State(st): State<Shared>, h: HeaderMap, Path(id): Path<String>) -> Response {
    guarded!(st, "POST", "/gmail/v1/users/me/messages/{id}/trash", h);
    let mut s = st.lock().unwrap();
    if !apply_labels(&mut s, &id, &["TRASH".into()], &["INBOX".into()]) {
        return json_response(404, fx::ERROR_404.into());
    }
    let m = s.messages.iter().find(|m| m.id == id).unwrap();
    json_response(
        200,
        json!({"id": m.id, "threadId": m.thread_id, "labelIds": m.labels}).to_string(),
    )
}

fn forbidden_delete() -> Response {
    json_response(
        403,
        json!({"error":{"code":403,"message":"Insufficient Permission","errors":[{"message":"Insufficient Permission","domain":"global","reason":"insufficientPermissions"}],"status":"PERMISSION_DENIED"}}).to_string(),
    )
}

/// Permanent delete is never allowed. The stand-in records the ids so a test sees any attempt.
async fn delete_message(
    State(st): State<Shared>,
    h: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    guarded!(st, "DELETE", "/gmail/v1/users/me/messages/{id}", h);
    st.lock().unwrap().refused_deletes.push(id);
    forbidden_delete()
}

async fn batch_delete(State(st): State<Shared>, h: HeaderMap, body: Bytes) -> Response {
    guarded!(st, "POST", "/gmail/v1/users/me/messages/batchDelete", h);
    let input: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    st.lock()
        .unwrap()
        .refused_deletes
        .extend(string_list(&input, "ids"));
    forbidden_delete()
}

async fn list_labels(State(st): State<Shared>, h: HeaderMap) -> Response {
    guarded!(st, "GET", "/gmail/v1/users/me/labels", h);
    let s = st.lock().unwrap();
    let mut labels: Vec<Value> = SYSTEM_LABELS
        .iter()
        .map(|l| json!({"id": l, "name": l, "type": "system"}))
        .collect();
    labels.extend(
        s.labels
            .iter()
            .map(|(id, name)| json!({"id": id, "name": name, "type": "user"})),
    );
    json_response(200, json!({"labels": labels}).to_string())
}

async fn create_label(State(st): State<Shared>, h: HeaderMap, body: Bytes) -> Response {
    guarded!(st, "POST", "/gmail/v1/users/me/labels", h);
    let input: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let Some(name) = input["name"].as_str().filter(|n| !n.is_empty()) else {
        return api_error(400, fx::ERROR_400_INVALID_RAW, &[]);
    };
    let mut s = st.lock().unwrap();
    if SYSTEM_LABELS.contains(&name) || s.labels.iter().any(|(_, n)| n == name) {
        return json_response(
            409,
            json!({"error":{"code":409,"message":"Label name exists or conflicts","status":"ALREADY_EXISTS"}}).to_string(),
        );
    }
    s.counter += 1;
    let id = format!("Label_{}", s.counter);
    s.labels.push((id.clone(), name.to_string()));
    json_response(
        200,
        json!({"id": id, "name": name, "type": "user", "messageListVisibility": "show", "labelListVisibility": "labelShow"}).to_string(),
    )
}

async fn create_draft(State(st): State<Shared>, h: HeaderMap, body: Bytes) -> Response {
    guarded!(st, "POST", "/gmail/v1/users/me/drafts", h);
    let parsed: Option<Value> = serde_json::from_slice(&body).ok();
    let message = parsed.as_ref().map(|v| &v["message"]);
    let raw = message
        .and_then(|m| m.get("raw")?.as_str())
        .and_then(|r| URL_SAFE_NO_PAD.decode(r.trim_end_matches('=')).ok())
        .and_then(|b| String::from_utf8(b).ok());
    let Some(raw) = raw else {
        return json_response(400, fx::ERROR_400_INVALID_RAW.into());
    };
    let thread = message.and_then(|m| m.get("threadId")?.as_str().map(String::from));
    let mut s = st.lock().unwrap();
    s.counter += 1;
    let id = format!("r-{}", s.counter);
    let message_id = format!("18c3f2a1b4d5e{:03x}", 0x6f7 + s.counter);
    s.drafts.push((raw, thread.clone()));
    let thread = thread.unwrap_or_else(|| message_id.clone());
    json_response(
        200,
        json!({"id": id, "message": {"id": message_id, "threadId": thread, "labelIds": ["DRAFT"]}})
            .to_string(),
    )
}

/// Busy blocks are the timed events that overlap the asked window, as Google reports them.
async fn free_busy(State(st): State<Shared>, h: HeaderMap, body: Bytes) -> Response {
    guarded!(st, "POST", "/calendar/v3/freeBusy", h);
    let input: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let (min, max) = (
        input["timeMin"].as_str().unwrap_or(""),
        input["timeMax"].as_str().unwrap_or(""),
    );
    let id = input["items"][0]["id"]
        .as_str()
        .unwrap_or("primary")
        .to_string();
    let s = st.lock().unwrap();
    let busy: Vec<Value> = s
        .events
        .iter()
        .filter_map(|e| {
            let (a, b) = (
                e["start"]["dateTime"].as_str()?,
                e["end"]["dateTime"].as_str()?,
            );
            let (pa, pb) = (
                chrono::DateTime::parse_from_rfc3339(a).ok()?,
                chrono::DateTime::parse_from_rfc3339(b).ok()?,
            );
            let (lo, hi) = (
                chrono::DateTime::parse_from_rfc3339(min).ok()?,
                chrono::DateTime::parse_from_rfc3339(max).ok()?,
            );
            (pa < hi && pb > lo).then(|| json!({"start": a, "end": b}))
        })
        .collect();
    json_response(
        200,
        json!({"kind": "calendar#freeBusy", "timeMin": min, "timeMax": max, "calendars": {id: {"busy": busy}}}).to_string(),
    )
}

// ---- Calendar ----

async fn calendar_list(State(st): State<Shared>, h: HeaderMap) -> Response {
    guarded!(st, "GET", "/calendar/v3/users/me/calendarList", h);
    let email = st.lock().unwrap().cfg.email.clone();
    json_response(200, fx::CALENDAR_LIST.replace("bob@example.com", &email))
}

async fn list_events(
    State(st): State<Shared>,
    h: HeaderMap,
    Path(_cal): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    guarded!(st, "GET", "/calendar/v3/calendars/{cal}/events", h);
    let s = st.lock().unwrap();
    let max: usize = q
        .get("maxResults")
        .and_then(|v| v.parse().ok())
        .unwrap_or(250);
    let start: usize = q.get("pageToken").and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut body: Value = serde_json::from_str(fx::CALENDAR_EVENTS_LIST).unwrap();
    body["summary"] = json!(s.cfg.email);
    let page: Vec<Value> = s.events.iter().skip(start).take(max).cloned().collect();
    body["items"] = Value::Array(page);
    if start + max < s.events.len() {
        body["nextPageToken"] = json!((start + max).to_string());
        body.as_object_mut().unwrap().remove("nextSyncToken");
    }
    json_response(200, body.to_string())
}

async fn insert_event(
    State(st): State<Shared>,
    h: HeaderMap,
    Path(_cal): Path<String>,
    Query(q): Query<HashMap<String, String>>,
    body: Bytes,
) -> Response {
    guarded!(st, "POST", "/calendar/v3/calendars/{cal}/events", h);
    let Ok(input) = serde_json::from_slice::<Value>(&body) else {
        return json_response(400, fx::ERROR_400_INVALID_RAW.into());
    };
    let mut s = st.lock().unwrap();
    // Google refuses a client-chosen id that already exists.
    if let Some(taken) = input["id"].as_str() {
        if s.events.iter().any(|e| e["id"] == taken) || s.deleted_events.contains(taken) {
            return json_response(409, json!({"error":{"code":409,"message":"The requested identifier already exists.","errors":[{"domain":"global","reason":"duplicate","message":"The requested identifier already exists."}],"status":"ALREADY_EXISTS"}}).to_string());
        }
    }
    s.counter += 1;
    let mut ev: Value = serde_json::from_str(fx::CALENDAR_EVENT).unwrap();
    let id = format!("fakeevent{:04}", s.counter);
    ev["id"] = json!(id);
    ev["iCalUID"] = json!(format!("{id}@google.com"));
    ev["htmlLink"] = json!(format!(
        "https://www.google.com/calendar/event?eid={}",
        URL_SAFE_NO_PAD.encode(&id)
    ));
    ev["creator"]["email"] = json!(s.cfg.email);
    ev["organizer"]["email"] = json!(s.cfg.email);
    for (k, v) in input.as_object().cloned().unwrap_or_default() {
        ev[k] = v;
    }
    if input["attendees"].is_array() {
        let me = s.cfg.email.clone();
        ev["attendees"] = with_organizer(&input["attendees"], &me);
    }
    let logged_id = ev["id"].as_str().unwrap_or(&id).to_string();
    s.send_updates.push(format!(
        "POST {logged_id} {}",
        q.get("sendUpdates").map_or("", String::as_str)
    ));
    // The inserting sign-in owns the event, so events.get can tell accounts apart.
    let chosen = input["id"].as_str().map(String::from);
    let family = h
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .and_then(|t| s.token_families.get(t).cloned());
    if let (Some(chosen), Some(family)) = (chosen, family) {
        s.event_owners.insert(chosen, family);
    }
    s.events.push(ev.clone());
    json_response(200, ev.to_string())
}

/// One event by id, as Google's events.get. A deleted id answers gone; an id from another
/// connected account reads as absent, because the stand-in's one calendar otherwise cannot
/// show what a second person's own calendar would look like.
async fn get_event(
    State(st): State<Shared>,
    h: HeaderMap,
    Path((_cal, id)): Path<(String, String)>,
) -> Response {
    guarded!(st, "GET", "/calendar/v3/calendars/{cal}/events/{id}", h);
    let s = st.lock().unwrap();
    if s.deleted_events.contains(&id) {
        return json_response(410, fx::ERROR_410_DELETED.into());
    }
    let family = h
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .and_then(|t| s.token_families.get(t));
    if let Some(family) = family {
        if s.event_owners.get(&id).is_some_and(|owner| owner != family) {
            return json_response(404, fx::ERROR_404.into());
        }
    }
    let Some(ev) = s.events.iter().find(|e| e["id"] == id.as_str()) else {
        return json_response(404, fx::ERROR_404.into());
    };
    json_response(200, ev.to_string())
}

async fn patch_event(
    State(st): State<Shared>,
    h: HeaderMap,
    Path((_cal, id)): Path<(String, String)>,
    Query(q): Query<HashMap<String, String>>,
    body: Bytes,
) -> Response {
    guarded!(st, "PATCH", "/calendar/v3/calendars/{cal}/events/{id}", h);
    let mut s = st.lock().unwrap();
    if s.deleted_events.contains(&id) {
        return json_response(410, fx::ERROR_410_DELETED.into());
    }
    let me = s.cfg.email.clone();
    let logged = format!(
        "PATCH {id} {}",
        q.get("sendUpdates").map_or("", String::as_str)
    );
    let input: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let Some(ev) = s.events.iter_mut().find(|e| e["id"] == id.as_str()) else {
        return json_response(404, fx::ERROR_404.into());
    };
    let guest = ev["organizer"]["email"].as_str().is_some_and(|o| o != me);
    let fields = input.as_object().cloned().unwrap_or_default();
    if guest {
        // A guest may change only their own answer, as Google enforces.
        if fields.keys().any(|k| k != "attendees") {
            return json_response(403, json!({"error":{"code":403,"message":"Forbidden for non-organizer","errors":[{"domain":"calendar","reason":"forbiddenForNonOrganizer","message":"Forbidden for non-organizer"}]}}).to_string());
        }
        let answer = input["attendees"]
            .as_array()
            .and_then(|a| a.iter().find(|g| g["email"] == me.as_str()))
            .and_then(|g| g["responseStatus"].as_str().map(String::from));
        if let (Some(answer), Some(list)) = (answer, ev["attendees"].as_array_mut()) {
            if let Some(g) = list.iter_mut().find(|g| g["email"] == me.as_str()) {
                g["responseStatus"] = json!(answer);
            }
        }
    } else {
        for (k, v) in fields {
            if k == "attendees" {
                ev[k] = with_organizer(&v, &me);
            } else {
                ev[k] = v;
            }
        }
    }
    let seq = ev["sequence"].as_i64().unwrap_or(0) + 1;
    ev["sequence"] = json!(seq);
    let body = ev.to_string();
    s.send_updates.push(logged);
    json_response(200, body)
}

async fn delete_event(
    State(st): State<Shared>,
    h: HeaderMap,
    Path((_cal, id)): Path<(String, String)>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    guarded!(st, "DELETE", "/calendar/v3/calendars/{cal}/events/{id}", h);
    let mut s = st.lock().unwrap();
    if s.deleted_events.contains(&id) {
        return json_response(410, fx::ERROR_410_DELETED.into());
    }
    let before = s.events.len();
    s.events.retain(|e| e["id"] != id.as_str());
    if s.events.len() == before {
        return json_response(404, fx::ERROR_404.into());
    }
    s.send_updates.push(format!(
        "DELETE {id} {}",
        q.get("sendUpdates").map_or("", String::as_str)
    ));
    s.deleted_events.insert(id);
    StatusCode::NO_CONTENT.into_response()
}

/// Guest list as Google stores it. Every guest answers "needsAction" until they reply, and the
/// organiser is listed as a guest who accepted once anyone else is invited.
fn with_organizer(sent: &Value, organizer: &str) -> Value {
    let mut out: Vec<Value> = sent
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|mut g| {
            if g["email"] == organizer {
                g["organizer"] = json!(true);
                g["self"] = json!(true);
            }
            if g["responseStatus"].is_null() {
                let own = g["email"] == organizer;
                g["responseStatus"] = json!(if own { "accepted" } else { "needsAction" });
            }
            g
        })
        .collect();
    if !out.is_empty() && !out.iter().any(|g| g["email"] == organizer) {
        out.insert(
            0,
            json!({"email": organizer, "organizer": true, "self": true, "responseStatus": "accepted"}),
        );
    }
    Value::Array(out)
}
