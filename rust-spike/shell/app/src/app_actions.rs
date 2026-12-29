//! Server tools for finding app actions, reading shipped public source, and calling app routes
//! through the server's own front door (`app_findAction`, `app_readSource`, `app_callAction`, F116).
use crate::route_catalog::{
    canonical_app_path, check_always_blocked, CatalogEntry, RouteCatalog, RouteOwner,
};
use crate::source_pack::SourcePack;
use axum::body::{to_bytes, Body};
use axum::extract::ConnectInfo;
use axum::http::{header, HeaderValue, Method, Request};
use axum::Router;
use moss_agents::approvals::{FamilyFacts, Risk, Tier, ToolFacts};
use moss_agents::gateway::ToolDef;
use moss_module_host::chat_tools::{ApprovalCardRecord, CardField};
use moss_module_host::manifest::{RouteChatClass, RouteConsentGate};
use regex::Regex;
use safety_core::access::AccessContext;
use safety_core::act_as::{GrantClaim, InternalFrontDoorMark, ACT_AS_HEADER, DEFAULT_GRANT_TTL};
use safety_core::db::DataContext;
use safety_core::http::Platform;
use safety_core::redact::{redact_json, redact_text, REDACTED};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;
use std::sync::{Arc, OnceLock, RwLock};
use tower::ServiceExt;
use uuid::Uuid;

pub const APP_MODULE_ID: &str = "_moss";
pub const FIND_ACTION_WIRE: &str = "app_findAction";
pub const READ_SOURCE_WIRE: &str = "app_readSource";
pub const CALL_ACTION_WIRE: &str = "app_callAction";
pub const MAX_CALL_RESULT_BYTES: usize = 16_000;
const MAX_RESPONSE_READ_BYTES: usize = 128 * 1024;

#[derive(Clone)]
pub struct AppActionCaller {
    pub catalog: Arc<RwLock<RouteCatalog>>,
    pub source_pack: Option<Arc<SourcePack>>,
    pub front_door: Arc<OnceLock<Router>>,
    pub local_origin: String,
    pub local_authority: String,
    pub platform: Arc<Platform>,
    pub modules: crate::modules::Slot,
}

#[derive(Clone, Debug)]
pub struct ParsedCall {
    pub method: Method,
    pub path: String,
    pub canonical_query: Option<String>,
    pub body: Option<Value>,
}

#[derive(Clone, Debug)]
pub struct CallActionOutcome {
    #[cfg(test)]
    pub status: u16,
    #[cfg(test)]
    pub ok: bool,
    pub cleaned_json: Value,
}

pub fn tool_defs() -> Vec<ToolDef> {
    let read_facts = ToolFacts {
        risk: Risk::Read,
        is_external: false,
        execution_auto: true,
        confirm_under_yolo: false,
        switch: None,
        family: Some(Some(FamilyFacts {
            default_tier: Tier::TrustedAuto,
            allowed_tiers: vec![Tier::TrustedAuto],
            stored_tier: None,
        })),
    };
    // Static fallback facts on `app_callAction` fail closed (`Destructive`); `ToolHost::resolve`
    // evaluates the exact target route's `ToolFacts` and `CallFacts` before every call.
    let call_fallback_facts = ToolFacts {
        risk: Risk::Destructive,
        is_external: false,
        execution_auto: false,
        confirm_under_yolo: true,
        switch: None,
        family: Some(Some(FamilyFacts {
            default_tier: Tier::AlwaysConfirm,
            allowed_tiers: vec![Tier::TrustedAuto, Tier::AlwaysConfirm],
            stored_tier: None,
        })),
    };
    vec![
        ToolDef {
            name: FIND_ACTION_WIRE.to_owned(),
            module: Some(APP_MODULE_ID.to_owned()),
            description: "Search Moss's own screens, settings, and module API actions by plain words.".to_owned(),
            input_schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "query": { "type": "string", "description": "Plain words describing the setting or action (e.g. 'weather unit', 'sharing', 'backup', 'check-in')." },
                    "area": { "type": "string", "description": "Optional area or module id ('core', 'settings', 'weather', 'tasks', ...)." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
                }
            }),
            facts: read_facts.clone(),
        },
        ToolDef {
            name: READ_SOURCE_WIRE.to_owned(),
            module: Some(APP_MODULE_ID.to_owned()),
            description: "Search or read public source files from the shipped source pack for this exact version of Moss.".to_owned(),
            input_schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "path": { "type": "string", "description": "Relative source path from a search result (e.g. 'rust-spike/shell/app/src/proactive_scan.rs'). Omit to list or search." },
                    "startLine": { "type": "integer", "minimum": 1 },
                    "lineCount": { "type": "integer", "minimum": 1, "maximum": 400 },
                    "prefix": { "type": "string", "description": "Optional path prefix filter when listing or searching." },
                    "query": { "type": "string", "description": "Plain words or identifier to search across public source files." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 40 }
                }
            }),
            facts: read_facts,
        },
        ToolDef {
            name: CALL_ACTION_WIRE.to_owned(),
            module: Some(APP_MODULE_ID.to_owned()),
            description: "Call one Moss app route as the signed-in person through Moss's own front door.".to_owned(),
            input_schema: json!({
                "type": "object",
                "additionalProperties": false,
                "required": ["method", "path"],
                "properties": {
                    "method": { "type": "string", "enum": ["GET", "POST", "PUT", "PATCH", "DELETE"] },
                    "path": { "type": "string", "description": "Concrete app route path starting with '/api/'." },
                    "query": { "type": "object", "description": "Optional query string key/value pairs." },
                    "body": { "description": "Optional JSON request body for POST, PUT, PATCH, or DELETE." }
                }
            }),
            facts: call_fallback_facts,
        },
    ]
}

/// The destructive routes "Ask before deleting" covers. Any other one, such as changing a role
/// or restoring a backup, always asks.
fn is_delete(entry: &CatalogEntry) -> bool {
    // Forgetting the legacy network record reads as a change to network access, so it asks.
    (entry.method == axum::http::Method::DELETE && entry.pattern != "/api/network/legacy")
        || entry.pattern == "/api/m/finance/finance/targets/remove"
}

pub fn facts_for_entry(entry: &CatalogEntry) -> ToolFacts {
    // A delete or send asks by its class, which the person's switch decides. With the switch
    // off it runs like any other change. `confirm_under_yolo` keeps asking whatever it says.
    let changes = |risk, confirm_under_yolo| ToolFacts {
        risk,
        is_external: false,
        execution_auto: true,
        confirm_under_yolo,
        switch: None,
        family: Some(Some(FamilyFacts {
            default_tier: Tier::TrustedAuto,
            allowed_tiers: vec![Tier::TrustedAuto, Tier::AlwaysConfirm],
            stored_tier: None,
        })),
    };
    if entry.outbound {
        // A route that both deletes and sends is not covered by the send switch alone.
        let also_more = matches!(
            entry.class,
            RouteChatClass::Destructive | RouteChatClass::Blocked
        );
        return changes(Risk::Outbound, also_more);
    }
    match entry.class {
        RouteChatClass::Read => ToolFacts {
            risk: Risk::Read,
            is_external: false,
            execution_auto: true,
            confirm_under_yolo: false,
            switch: None,
            family: Some(Some(FamilyFacts {
                default_tier: Tier::TrustedAuto,
                allowed_tiers: vec![Tier::TrustedAuto],
                stored_tier: None,
            })),
        },
        RouteChatClass::Write => changes(Risk::Write, false),
        RouteChatClass::Destructive => changes(Risk::Destructive, !is_delete(entry)),
        RouteChatClass::Blocked => ToolFacts {
            risk: Risk::Destructive,
            is_external: false,
            execution_auto: false,
            confirm_under_yolo: true,
            switch: None,
            family: Some(Some(FamilyFacts {
                default_tier: Tier::AlwaysConfirm,
                allowed_tiers: vec![Tier::AlwaysConfirm],
                stored_tier: None,
            })),
        },
    }
}

fn percent_encode_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn parse_call_input(input: &Value) -> Result<ParsedCall, Value> {
    let Some(obj) = input.as_object() else {
        return Err(
            json!({ "ok": false, "error": "invalid_input", "message": "Expected a JSON object with method and path." }),
        );
    };
    let method_raw = obj
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    let method = match method_raw.as_str() {
        "GET" => Method::GET,
        "POST" => Method::POST,
        "PUT" => Method::PUT,
        "PATCH" => Method::PATCH,
        "DELETE" => Method::DELETE,
        _ => {
            return Err(json!({
                "ok": false,
                "error": "invalid_method",
                "message": "Method must be one of GET, POST, PUT, PATCH, or DELETE."
            }))
        }
    };

    let raw_path = obj.get("path").and_then(Value::as_str).unwrap_or("").trim();
    let Some(clean_path) = canonical_app_path(raw_path) else {
        return Err(json!({
            "ok": false,
            "error": "invalid_path",
            "message": "Path must be a canonical relative route path without '..', '//', or a query string."
        }));
    };

    let canonical_query = match obj.get("query") {
        None | Some(Value::Null) => None,
        Some(Value::Object(qmap)) => {
            let mut pairs: BTreeMap<&str, String> = BTreeMap::new();
            for (k, v) in qmap {
                if k.is_empty() {
                    continue;
                }
                let rendered = match v {
                    Value::Null => continue,
                    Value::String(s) => s.clone(),
                    Value::Bool(b) => b.to_string(),
                    Value::Number(n) => n.to_string(),
                    _ => {
                        return Err(json!({
                            "ok": false,
                            "error": "invalid_query",
                            "message": "Query values must be strings, numbers, or booleans."
                        }))
                    }
                };
                pairs.insert(k.as_str(), rendered);
            }
            if pairs.is_empty() {
                None
            } else {
                let encoded: Vec<String> = pairs
                    .into_iter()
                    .map(|(k, v)| {
                        format!(
                            "{}={}",
                            percent_encode_component(k),
                            percent_encode_component(&v)
                        )
                    })
                    .collect();
                Some(encoded.join("&"))
            }
        }
        Some(_) => {
            return Err(json!({
                "ok": false,
                "error": "invalid_query",
                "message": "query must be a JSON object."
            }))
        }
    };

    let body = match obj.get("body") {
        None | Some(Value::Null) if method == Method::GET => None,
        None => None,
        Some(v) if method == Method::GET && !v.is_null() => {
            return Err(json!({
                "ok": false,
                "error": "body_not_allowed_on_get",
                "message": "GET requests cannot carry a request body; pass parameters in query."
            }))
        }
        Some(v) => Some(v.clone()),
    };

    Ok(ParsedCall {
        method,
        path: clean_path.to_owned(),
        canonical_query,
        body,
    })
}

/// Scrubs high-entropy live tokens, PEM blocks, and secret-named fields, and caps byte length.
pub fn clean_secret_text(raw: &str) -> String {
    static TOKEN_PATTERNS: OnceLock<Vec<Regex>> = OnceLock::new();
    let patterns = TOKEN_PATTERNS.get_or_init(|| {
        vec![
            Regex::new(
                r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?-----END [A-Z0-9 ]*PRIVATE KEY-----",
            )
            .expect("pem block regex"),
            Regex::new(r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----").expect("pem header regex"),
            Regex::new(r"\bsk-ant-[A-Za-z0-9_-]{16,}").expect("anthropic token regex"),
            Regex::new(r"\bsk-proj-[A-Za-z0-9_-]{16,}").expect("openai proj token regex"),
            Regex::new(r"\bsk-[A-Za-z0-9]{24,}").expect("sk token regex"),
            Regex::new(r"\bgh[pousr]_[A-Za-z0-9]{24,}").expect("github token regex"),
            Regex::new(r"\bAKIA[0-9A-Z]{16}\b").expect("aws key regex"),
            Regex::new(r"\beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}")
                .expect("jwt regex"),
        ]
    });
    let mut scrubbed = redact_text(raw);
    for re in patterns {
        scrubbed = re.replace_all(&scrubbed, REDACTED).into_owned();
    }
    scrubbed
}

pub fn clean_json_value(value: &Value) -> Value {
    let first = redact_json(value);
    scrub_value_tokens(&first)
}

fn scrub_value_tokens(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), scrub_value_tokens(v)))
                .collect(),
        ),
        Value::Array(arr) => Value::Array(arr.iter().map(scrub_value_tokens).collect()),
        Value::String(s) => Value::String(clean_secret_text(s)),
        other => other.clone(),
    }
}

pub fn cap_serialized_result(mut payload: Value) -> String {
    let serialized = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_owned());
    if serialized.len() <= MAX_CALL_RESULT_BYTES {
        return serialized;
    }
    let preview = truncate_utf8(&clean_secret_text(&serialized), MAX_CALL_RESULT_BYTES / 2);
    if let Some(obj) = payload.as_object_mut() {
        obj.insert("truncated".to_owned(), Value::Bool(true));
        obj.insert("body".to_owned(), Value::String(preview));
    }
    serde_json::to_string(&payload).unwrap_or_else(|_| {
        r#"{"ok":true,"truncated":true,"message":"Response truncated to 16 KB."}"#.to_owned()
    })
}

fn truncate_utf8(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = s[..end].to_owned();
    out.push('…');
    out
}

async fn actor_is_admin_and_wellness_consent(
    caller: &AppActionCaller,
    actor: &AccessContext,
    need_wellness_consent: bool,
) -> Result<(bool, bool), Value> {
    let cx = DataContext::open(&caller.platform.app, actor).await.map_err(|_| {
        json!({ "ok": false, "error": "database_unavailable", "message": "Database unavailable." })
    })?;
    let is_admin: bool = cx
        .db()
        .query_one("SELECT app.current_actor_is_admin()", &[])
        .await
        .map_err(|_| {
            json!({ "ok": false, "error": "database_unavailable", "message": "Database unavailable." })
        })?
        .get(0);
    let wellness_consent = if need_wellness_consent {
        cx.db()
            .query_opt(
                "SELECT value_json FROM app.preferences WHERE owner_user_id = $1 AND key = 'wellness.ai_consent_granted'",
                &[&actor.actor_user_id()],
            )
            .await
            .map_err(|_| {
                json!({ "ok": false, "error": "database_unavailable", "message": "Database unavailable." })
            })?
            .and_then(|r| r.get::<_, Value>(0).as_bool())
            .unwrap_or(true)
    } else {
        true
    };
    let _ = cx.commit().await;
    Ok((is_admin, wellness_consent))
}

/// Runs on a blocking thread because the module host's per-account check blocks on its own
/// runtime, which panics inside an async task.
async fn enabled_modules_for_actor(
    caller: &AppActionCaller,
    actor: &AccessContext,
) -> BTreeSet<String> {
    let app = caller
        .modules
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|m| m.application.clone()));
    let Some(application) = app else {
        return BTreeSet::new();
    };
    let actor = actor.clone();
    tokio::task::spawn_blocking(move || {
        application
            .installer
            .enabled_module_ids(&actor)
            .unwrap_or_default()
    })
    .await
    .unwrap_or_default()
}

pub fn check_entry_permissions(
    entry: &CatalogEntry,
    is_admin: bool,
    wellness_consent: bool,
) -> Result<(), Value> {
    if entry.admin_only && !is_admin {
        return Err(json!({
            "ok": false,
            "error": "forbidden",
            "status": 403,
            "message": "Administrator permission is required for this setting."
        }));
    }
    if entry.consent == RouteConsentGate::Ai && !wellness_consent {
        return Err(json!({
            "ok": false,
            "error": "consent_off",
            "code": "WELLNESS_CONSENT_REQUIRED",
            "message": "Wellness assistant access is turned off for your account."
        }));
    }
    Ok(())
}

pub async fn preflight_call(
    caller: &AppActionCaller,
    actor: &AccessContext,
    parsed: &ParsedCall,
    check_db: bool,
) -> Result<CatalogEntry, Value> {
    let entry = {
        let guard = caller.catalog.read().unwrap_or_else(|e| e.into_inner());
        guard
            .match_request(&parsed.method, &parsed.path)
            .map(|(e, _)| e.clone())
    };
    let Some(entry) = entry else {
        return Err(json!({
            "ok": false,
            "error": "unknown_action",
            "message": format!("No Moss route matches {} {}.", parsed.method, parsed.path)
        }));
    };

    if let Some(reason) = check_always_blocked(&parsed.method, &entry.pattern) {
        return Err(json!({
            "ok": false,
            "error": "blocked_action",
            "reason": reason,
            "message": "This route is blocked from chat access."
        }));
    }
    if entry.class == RouteChatClass::Blocked {
        return Err(json!({
            "ok": false,
            "error": "blocked_action",
            "reason": entry.blocked_because,
            "message": "This route is blocked from chat access."
        }));
    }

    if let RouteOwner::Module(mod_id) = &entry.owner {
        let has_host = caller.modules.lock().ok().is_some_and(|g| g.is_some());
        if has_host
            && !enabled_modules_for_actor(caller, actor)
                .await
                .contains(mod_id)
        {
            return Err(json!({
                "ok": false,
                "error": "module_disabled",
                "message": format!("Module '{mod_id}' is not installed or enabled for your account.")
            }));
        }
    }

    if check_db && (entry.admin_only || entry.consent == RouteConsentGate::Ai) {
        let (is_admin, wellness_ok) = actor_is_admin_and_wellness_consent(
            caller,
            actor,
            entry.consent == RouteConsentGate::Ai,
        )
        .await?;
        check_entry_permissions(&entry, is_admin, wellness_ok)?;
    }

    Ok(entry)
}

pub fn build_approval_card(
    entry: &CatalogEntry,
    parsed: &ParsedCall,
    tainted_outside: bool,
) -> ApprovalCardRecord {
    let title = entry
        .title
        .clone()
        .unwrap_or_else(|| "Action request".to_owned());
    let danger = entry.class == RouteChatClass::Destructive || entry.outbound;

    let mut target = format!("{} {}", parsed.method.as_str(), parsed.path);
    if entry.class == RouteChatClass::Destructive {
        target.push_str(" · This can't be undone.");
    } else if entry.outbound {
        target.push_str(" · Sends data outside Moss.");
    } else if tainted_outside {
        target.push_str(" · Confirming because outside content entered this chat.");
    }

    let mut fields = vec![CardField {
        label: "Action".to_owned(),
        value: clean_secret_text(&title),
    }];
    if let Some(q) = &parsed.canonical_query {
        fields.push(CardField {
            label: "Query".to_owned(),
            value: truncate_utf8(&clean_secret_text(q), 240),
        });
    }
    if let Some(body) = &parsed.body {
        let cleaned = clean_json_value(body);
        if let Some(obj) = cleaned.as_object() {
            for (k, v) in obj.iter().take(12) {
                let rendered = match v {
                    Value::String(s) => s.clone(),
                    other => serde_json::to_string(other).unwrap_or_default(),
                };
                fields.push(CardField {
                    label: truncate_utf8(&clean_secret_text(k), 80),
                    value: truncate_utf8(&clean_secret_text(&rendered), 300),
                });
            }
        } else {
            let rendered = serde_json::to_string(&cleaned).unwrap_or_default();
            fields.push(CardField {
                label: "Payload".to_owned(),
                value: truncate_utf8(&clean_secret_text(&rendered), 300),
            });
        }
    }

    ApprovalCardRecord {
        batch: false,
        title: clean_secret_text(&title),
        target: clean_secret_text(&target),
        fields,
        version: None,
        content: None,
        danger,
    }
}

pub async fn execute_find_action(
    caller: &AppActionCaller,
    actor: &AccessContext,
    input: &Value,
) -> String {
    let query = input.get("query").and_then(Value::as_str);
    let area = input.get("area").and_then(Value::as_str);
    let limit = input.get("limit").and_then(Value::as_u64).unwrap_or(15) as usize;
    let is_admin = actor_is_admin_and_wellness_consent(caller, actor, false)
        .await
        .map(|(admin, _)| admin)
        .unwrap_or(false);
    let enabled = enabled_modules_for_actor(caller, actor).await;
    let matches = {
        let guard = caller.catalog.read().unwrap_or_else(|e| e.into_inner());
        guard.find_actions(query, area, &enabled, is_admin, limit)
    };
    cap_serialized_result(json!({
        "ok": true,
        "actions": matches,
    }))
}

pub fn execute_read_source(caller: &AppActionCaller, input: &Value) -> String {
    let Some(pack) = &caller.source_pack else {
        return json!({
            "ok": false,
            "error": "source_pack_unavailable",
            "message": "Shipped source pack is not available on this build."
        })
        .to_string();
    };
    if let Some(path) = input
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        let start_line = input.get("startLine").and_then(Value::as_u64).unwrap_or(1) as usize;
        let line_count = input
            .get("lineCount")
            .and_then(Value::as_u64)
            .unwrap_or(200) as usize;
        match pack.read_excerpt(path, start_line, line_count) {
            Ok(excerpt) => cap_serialized_result(json!({
                "ok": true,
                "excerpt": excerpt,
            })),
            Err(err) => json!({
                "ok": false,
                "error": "read_source_refused",
                "message": clean_secret_text(&err.to_string()),
            })
            .to_string(),
        }
    } else {
        let prefix = input.get("prefix").and_then(Value::as_str);
        let query = input.get("query").and_then(Value::as_str);
        let limit = input.get("limit").and_then(Value::as_u64).unwrap_or(20) as usize;
        match pack.list_or_search(prefix, query, limit) {
            Ok(matches) => cap_serialized_result(json!({
                "ok": true,
                "version": pack.version(),
                "matches": matches,
            })),
            Err(err) => json!({
                "ok": false,
                "error": "read_source_refused",
                "message": clean_secret_text(&err.to_string()),
            })
            .to_string(),
        }
    }
}

pub async fn execute_call_action(
    caller: &AppActionCaller,
    actor: &AccessContext,
    thread_id: Uuid,
    turn_id: &str,
    input: &Value,
    check_db_preflight: bool,
) -> Result<CallActionOutcome, Value> {
    let parsed = parse_call_input(input)?;
    let entry = preflight_call(caller, actor, &parsed, check_db_preflight).await?;
    let Some(router) = caller.front_door.get().cloned() else {
        return Err(json!({
            "ok": false,
            "error": "server_starting",
            "message": "The front-door router is still starting."
        }));
    };

    let grant_token = caller.platform.act_as.issue(
        GrantClaim {
            actor_user_id: actor.actor_user_id(),
            thread_id,
            turn_id: turn_id.to_owned(),
            method: parsed.method.clone(),
            path: parsed.path.clone(),
        },
        DEFAULT_GRANT_TTL,
    );

    let uri = match &parsed.canonical_query {
        Some(q) => format!("{}?{q}", parsed.path),
        None => parsed.path.clone(),
    };
    let mut builder = Request::builder()
        .method(parsed.method.clone())
        .uri(&uri)
        .header(header::HOST, caller.local_authority.as_str())
        .header(header::ACCEPT, "application/json")
        .header(ACT_AS_HEADER, grant_token.as_str());
    if parsed.method != Method::GET && parsed.method != Method::HEAD {
        builder = builder.header(header::ORIGIN, caller.local_origin.as_str());
    }
    let body_bytes = match &parsed.body {
        Some(v) => {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
            serde_json::to_vec(v).unwrap_or_default()
        }
        None => Vec::new(),
    };
    let mut request = builder.body(Body::from(body_bytes)).map_err(|_| {
        json!({
            "ok": false,
            "error": "request_build_failed",
            "message": "Could not construct front-door request."
        })
    })?;
    request
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 0))));
    request.extensions_mut().insert(InternalFrontDoorMark);
    // Belt-and-suspenders: ensure no sign-in header can ever be attached.
    request.headers_mut().remove(header::COOKIE);
    request.headers_mut().remove(header::AUTHORIZATION);

    let mut response = router.oneshot(request).await.map_err(|_| {
        json!({
            "ok": false,
            "error": "dispatch_failed",
            "message": "Front-door request failed."
        })
    })?;
    response.headers_mut().remove(header::SET_COOKIE);

    let status = response.status().as_u16();
    let ok = response.status().is_success();
    let raw_bytes = to_bytes(response.into_body(), MAX_RESPONSE_READ_BYTES)
        .await
        .unwrap_or_default();

    let mut parsed_body: Value = match serde_json::from_slice::<Value>(&raw_bytes) {
        Ok(val) => val,
        Err(_) => {
            let text = String::from_utf8_lossy(&raw_bytes);
            Value::String(truncate_utf8(&text, MAX_CALL_RESULT_BYTES))
        }
    };

    // Module-scoped credential value redaction (in addition to structural & token redaction).
    let module_for_sanitize = match &entry.owner {
        RouteOwner::Module(id) => Some(id.as_str()),
        RouteOwner::Core if parsed.path.starts_with("/api/me/weather-") => Some("weather"),
        RouteOwner::Core => None,
    };
    if let Some(mod_id) = module_for_sanitize {
        let app = caller
            .modules
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|m| m.application.clone()));
        if let Some(application) = app {
            // The host's reply cleaner can block on its own runtime, so it runs off the async task.
            let (actor, mod_id) = (actor.clone(), mod_id.to_owned());
            let body = std::mem::take(&mut parsed_body);
            parsed_body = tokio::task::spawn_blocking(move || {
                let mut body = body;
                match application
                    .installer
                    .sanitize_module_reply(&actor, &mod_id, &mut body)
                {
                    Ok(()) => body,
                    Err(_) => Value::String(REDACTED.to_owned()),
                }
            })
            .await
            .unwrap_or_else(|_| Value::String(REDACTED.to_owned()));
        }
    }

    let mut cleaned_body = clean_json_value(&parsed_body);
    // Guarantee the minted single-use pass can never appear in the tool output even if echoed.
    if serde_json::to_string(&cleaned_body)
        .unwrap_or_default()
        .contains(&grant_token)
    {
        cleaned_body = Value::String(REDACTED.to_owned());
    }

    let _ = HeaderValue::from_static("no-store");
    let cleaned_json = json!({
        "ok": ok,
        "status": status,
        "body": cleaned_body,
    });

    Ok(CallActionOutcome {
        #[cfg(test)]
        status,
        #[cfg(test)]
        ok,
        cleaned_json,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::route_catalog::{build_startup_catalog, DeclaredShellRoute};
    use axum::http::HeaderMap;
    use axum::response::IntoResponse;
    use axum::routing::put;
    use axum::Json;
    use moss_module_host::manifest::RouteContentOrigin;
    use moss_module_host::manifest::{BlockedReason, RouteChat};
    use portability::secrets::Env;
    use safety_core::auth::SessionCookies;
    use safety_core::db::{Database, RuntimeRole};
    use safety_core::origin::TrustedOrigins;
    use safety_core::secret::SecretCipher;

    fn test_platform() -> Arc<Platform> {
        let pool = |role| Database::unconnected("postgres://nobody@127.0.0.1:1/none", role);
        let mut env = Env::new();
        env.insert("NODE_ENV".into(), "test".into());
        Arc::new(Platform {
            app: pool(RuntimeRole::App),
            auth: pool(RuntimeRole::Auth),
            sessions: SessionCookies::from_env(&env).unwrap(),
            connectors: SecretCipher::connectors(&Env::new()).unwrap(),
            origins: TrustedOrigins::from_env(&Env::new(), 4455).unwrap(),
            act_as: Default::default(),
        })
    }

    fn test_caller(router: Router, routes: Vec<DeclaredShellRoute>) -> AppActionCaller {
        let catalog = build_startup_catalog(&routes, &[]).expect("valid test catalog");
        let lock = Arc::new(OnceLock::new());
        let _ = lock.set(router);
        AppActionCaller {
            catalog: Arc::new(RwLock::new(catalog)),
            source_pack: None,
            front_door: lock,
            local_origin: "https://localhost:4455".to_owned(),
            local_authority: "localhost:4455".to_owned(),
            platform: test_platform(),
            modules: Arc::new(std::sync::Mutex::new(None)),
        }
    }

    #[tokio::test]
    async fn front_door_strips_grant_and_cookies_and_cleans_secrets_from_result() {
        let platform = test_platform();
        let platform_for_guard = platform.clone();

        // Simulate the front-door act-as guard + a route that tries to inspect headers, set a
        // cookie, and return secret fields and live API tokens.
        let front_door = Router::new()
            .route(
                "/api/me/notification-digest-preference",
                put(|headers: HeaderMap, axum::Extension(access): axum::Extension<AccessContext>, Json(body): Json<Value>| async move {
                    let leaked_grant = headers.contains_key(ACT_AS_HEADER);
                    let leaked_cookie = headers.contains_key(header::COOKIE);
                    let leaked_auth = headers.contains_key(header::AUTHORIZATION);
                    let secret_tok = format!("sk-ant-oat01-{}", "Z".repeat(28));
                    let mut resp = Json(json!({
                        "actor": access.actor_user_id().to_string(),
                        "saved": body,
                        "sawPass": leaked_grant,
                        "sawSessionHdr": leaked_cookie,
                        "sawAuthzHdr": leaked_auth,
                        "apiKey": "super-secret-api-key-value",
                        "rawNote": format!("Bearer topsecret123 and {secret_tok} and https://alice:hunter2@mail.example.com/inbox"),
                    }))
                    .into_response();
                    resp.headers_mut().insert(
                        header::SET_COOKIE,
                        HeaderValue::from_static("session=stolen; HttpOnly"),
                    );
                    resp
                }),
            )
            .layer(axum::middleware::from_fn(move |mut req: Request<Body>, next: axum::middleware::Next| {
                let pf = platform_for_guard.clone();
                async move {
                    assert!(req.extensions().get::<InternalFrontDoorMark>().is_some());
                    assert!(!req.headers().contains_key(header::COOKIE));
                    assert!(!req.headers().contains_key(header::AUTHORIZATION));
                    let tok = req
                        .headers()
                        .get(ACT_AS_HEADER)
                        .unwrap()
                        .to_str()
                        .unwrap()
                        .to_owned();
                    req.headers_mut().remove(ACT_AS_HEADER);
                    let claim = pf
                        .act_as
                        .consume(&tok, req.method(), req.uri().path())
                        .expect("valid single-use pass");
                    req.extensions_mut()
                        .insert(AccessContext::new(claim.actor_user_id, "test-req"));
                    let mut resp = next.run(req).await;
                    resp.headers_mut().remove(header::SET_COOKIE);
                    resp
                }
            }));

        let routes = vec![
            DeclaredShellRoute {
                method: "PUT",
                pattern: "/api/me/notification-digest-preference",
                admin_only: false,
                chat: Some(RouteChat {
                    class: RouteChatClass::Write,
                    title: Some("Update email notification digest preference".into()),
                    blocked_because: None,
                    content: Some(RouteContentOrigin::Own),
                    consent: None,
                    outbound: None,
                    covered_by: None,
                }),
            },
            DeclaredShellRoute {
                method: "POST",
                pattern: "/api/auth/sign-in/email",
                admin_only: false,
                chat: Some(RouteChat {
                    class: RouteChatClass::Blocked,
                    title: None,
                    blocked_because: Some(BlockedReason::AuthSession),
                    content: None,
                    consent: None,
                    outbound: None,
                    covered_by: None,
                }),
            },
        ];

        let mut caller = test_caller(front_door, routes);
        caller.platform = platform;

        let actor_id = Uuid::new_v4();
        let actor = AccessContext::new(actor_id, "chat-turn");
        let outcome = execute_call_action(
            &caller,
            &actor,
            Uuid::new_v4(),
            "turn-42",
            &json!({
                "method": "PUT",
                "path": "/api/me/notification-digest-preference",
                "headers": {
                    "Cookie": "session=smuggled",
                    "Authorization": "Bearer smuggled"
                },
                "body": { "enabled": true }
            }),
            false,
        )
        .await
        .expect("call succeeds");

        assert!(outcome.ok);
        assert_eq!(outcome.status, 200);
        let body = &outcome.cleaned_json["body"];
        assert_eq!(body["actor"], actor_id.to_string());
        assert_eq!(body["sawPass"], false);
        assert_eq!(body["sawSessionHdr"], false);
        assert_eq!(body["sawAuthzHdr"], false);
        assert_eq!(body["apiKey"], REDACTED);
        let note = body["rawNote"].as_str().unwrap();
        assert!(!note.contains("topsecret123"), "bearer leaked: {note}");
        assert!(
            !note.contains("sk-ant-oat01"),
            "anthropic token leaked: {note}"
        );
        assert!(!note.contains("hunter2"), "url password leaked: {note}");
        let serialized = serde_json::to_string(&outcome.cleaned_json).unwrap();
        assert!(!serialized.contains("session=stolen"));

        // Always-blocked routes are deterministically refused before any pass is minted.
        let refused = execute_call_action(
            &caller,
            &actor,
            Uuid::new_v4(),
            "turn-43",
            &json!({
                "method": "POST",
                "path": "/api/auth/sign-in/email",
                "body": { "email": "a@b.c", "password": "x" }
            }),
            false,
        )
        .await
        .expect_err("blocked route must be refused");
        assert_eq!(refused["error"], "blocked_action");
    }

    #[test]
    fn get_with_body_and_non_canonical_paths_are_refused() {
        let bad_get = parse_call_input(&json!({
            "method": "GET",
            "path": "/api/hello",
            "body": { "unexpected": true }
        }));
        assert!(bad_get.is_err());

        let traversal = parse_call_input(&json!({
            "method": "GET",
            "path": "/api/me/../auth/sign-out"
        }));
        assert!(traversal.is_err());
    }
}
