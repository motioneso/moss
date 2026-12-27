//! Read-only owner-scoped diagnostics tools for Moss chat (`app_readJobHistory`,
//! `app_readRecentErrors`, `app_readConnectionHealth`).
//!
//! Every query runs through `DataContext` (`jarvis_app_runtime`) with PostgreSQL row-level
//! security enforced AND explicit owner filtering. Admins get no cross-user private-data bypass.
//! Secrets, credentials, tokens, and raw logs with private content never leave these tools.

use chrono::{DateTime, Duration as ChronoDuration, SecondsFormat, Utc};
use moss_agents::approvals::{FamilyFacts, Risk, Tier, ToolFacts};
use moss_agents::gateway::ToolDef;
use safety_core::access::AccessContext;
use safety_core::db::{DataContext, Database};
use safety_core::redact::{redact_json, redact_text};
use serde_json::{json, Value};

use crate::app_actions::APP_MODULE_ID;

pub const READ_JOB_HISTORY_WIRE: &str = "app_readJobHistory";
pub const READ_RECENT_ERRORS_WIRE: &str = "app_readRecentErrors";
pub const READ_CONNECTION_HEALTH_WIRE: &str = "app_readConnectionHealth";

pub const MAX_DIAG_BYTES: usize = 16_000;
const DEFAULT_LIMIT: i64 = 10;
const MAX_LIMIT: i64 = 20;
const DEFAULT_SINCE_HOURS: i64 = 24;
const MAX_SINCE_HOURS: i64 = 168;
const LABEL_MAX: usize = 120;
const MESSAGE_MAX: usize = 240;
const OUTLOOK_BROWSER_PROVIDER: &str = "outlook-browser";

fn read_facts() -> ToolFacts {
    ToolFacts {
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
    }
}

pub fn tool_defs() -> Vec<ToolDef> {
    let facts = read_facts();
    vec![
        ToolDef {
            name: READ_JOB_HISTORY_WIRE.to_owned(),
            module: Some(APP_MODULE_ID.to_owned()),
            description: "Read your own recent background job history, per-queue totals, failures, and stuck counts.".to_owned(),
            input_schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "queuePrefix": {
                        "type": "string",
                        "maxLength": 80,
                        "description": "Optional queue prefix filter (e.g. 'chat.', 'notifications.', 'm-')."
                    },
                    "sinceHours": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 168,
                        "description": "Look-back window in hours (default 24, max 168)."
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 20,
                        "description": "Maximum items per list (default 10, max 20)."
                    }
                }
            }),
            facts: facts.clone(),
        },
        ToolDef {
            name: READ_RECENT_ERRORS_WIRE.to_owned(),
            module: Some(APP_MODULE_ID.to_owned()),
            description: "Read your own recent recorded errors and failed action outcomes, without raw logs or secrets.".to_owned(),
            input_schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "feature": {
                        "type": "string",
                        "maxLength": 80,
                        "description": "Optional feature or module filter (e.g. 'chat', 'calendar', 'email', 'connectors')."
                    },
                    "sinceHours": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 168,
                        "description": "Look-back window in hours (default 24, max 168)."
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 20,
                        "description": "Maximum items per list (default 10, max 20)."
                    }
                }
            }),
            facts: facts.clone(),
        },
        ToolDef {
            name: READ_CONNECTION_HEALTH_WIRE.to_owned(),
            module: Some(APP_MODULE_ID.to_owned()),
            description: "Read health, last sync time, and fixed error labels for your own connected accounts.".to_owned(),
            input_schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "provider": {
                        "type": "string",
                        "maxLength": 80,
                        "description": "Optional provider id filter (e.g. 'google-calendar', 'google-email', 'outlook-browser')."
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 20,
                        "description": "Maximum connections to return (default 10, max 20)."
                    }
                }
            }),
            facts,
        },
    ]
}

fn clamp_limit(args: &Value) -> i64 {
    args.get("limit")
        .and_then(Value::as_i64)
        .map(|n| n.clamp(1, MAX_LIMIT))
        .unwrap_or(DEFAULT_LIMIT)
}

fn clamp_since(args: &Value) -> DateTime<Utc> {
    let hours = args
        .get("sinceHours")
        .and_then(Value::as_i64)
        .map(|n| n.clamp(1, MAX_SINCE_HOURS))
        .unwrap_or(DEFAULT_SINCE_HOURS);
    Utc::now() - ChronoDuration::hours(hours)
}

fn opt_filter(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(80).collect())
}

fn escape_like(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn iso(time: Option<DateTime<Utc>>) -> Option<String> {
    time.map(|t| t.to_rfc3339_opts(SecondsFormat::Millis, true))
}

fn safe_label(raw: &str) -> String {
    redact_text(raw).chars().take(LABEL_MAX).collect()
}

fn safe_message(raw: &str) -> String {
    let cleaned = moss_agents::redact::redact_line(&redact_text(raw));
    cleaned.chars().take(MESSAGE_MAX).collect()
}

/// Maps raw sync error strings to fixed diagnostic labels, never echoing stored raw text or
/// credentials. Mirrors Piece 1 (`packages/connectors/src/connection-diagnostics.ts`).
pub fn classify_sync_error_label(
    raw: Option<&str>,
    failed: bool,
    status_error: bool,
) -> Option<&'static str> {
    if let Some(err) = raw {
        let lower = err.to_ascii_lowercase();
        if lower.contains("revok") {
            return Some("revoked");
        }
        if lower.contains("auth")
            || lower.contains("401")
            || lower.contains("403")
            || lower.contains("token")
            || lower.contains("sign-in")
            || lower.contains("signin")
        {
            return Some("auth-failed");
        }
        if lower.contains("rate") || lower.contains("429") || lower.contains("quota") {
            return Some("rate-limited");
        }
        if lower.contains("timeout") || lower.contains("timed out") || lower.contains("deadline") {
            return Some("timeout");
        }
        if lower.contains("helper") || lower.contains("unreachable") || lower.contains("connect") {
            return Some("helper-unavailable");
        }
        if !lower.trim().is_empty() {
            return Some("sync-error");
        }
    }
    if failed || status_error {
        Some("sync-error")
    } else {
        None
    }
}

fn outlook_labels(state: &str, failures: i64) -> (&'static str, Option<&'static str>) {
    match state {
        "partial" => {
            if failures > 0 {
                ("partial", Some("scan-incomplete-or-helper-unreachable"))
            } else {
                ("partial", Some("scan-incomplete"))
            }
        }
        "sign-in-needed" => ("sign-in-needed", Some("sign-in-needed")),
        "source-changed" => ("source-changed", Some("source-changed")),
        "settings-not-found" => ("settings-not-found", Some("settings-not-found")),
        "disconnected" => ("disconnected", Some("disconnected")),
        "stale" => ("stale", Some("stale")),
        "collecting" => ("collecting", None),
        _ => ("healthy", None),
    }
}

fn finalize_json(value: Value) -> String {
    let cleaned = redact_json(&value);
    let rendered = cleaned.to_string();
    if rendered.len() <= MAX_DIAG_BYTES {
        return rendered;
    }
    let mut truncated = json!({
        "ok": true,
        "truncated": true,
        "note": "Diagnostic output exceeded size limit; narrow your filter or lower limit."
    });
    if let (Some(src), Some(dst)) = (cleaned.as_object(), truncated.as_object_mut()) {
        for (k, v) in src {
            if matches!(k.as_str(), "observedAt" | "ok" | "truncated") {
                continue;
            }
            dst.insert(k.clone(), v.clone());
            if Value::Object(dst.clone()).to_string().len() > MAX_DIAG_BYTES {
                dst.remove(k);
                break;
            }
        }
    }
    truncated.to_string()
}

/// Reads the asking person's own recent job runs and per-queue totals from `moss_queue.jobs`.
pub async fn read_job_history(
    database: &Database,
    access: &AccessContext,
    args: &Value,
) -> Result<String, String> {
    let limit = clamp_limit(args);
    let since = clamp_since(args);
    let stuck_cutoff = Utc::now() - ChronoDuration::minutes(15);
    let prefix_pattern = opt_filter(args, "queuePrefix").map(|p| format!("{}%", escape_like(&p)));
    let actor = access.actor_user_id();

    let cx = DataContext::open(database, access)
        .await
        .map_err(|_| "Job history is unavailable right now.".to_owned())?;

    let fetch_limit = limit + 1;
    let recent_rows = cx
        .db()
        .query(
            "SELECT queue, state, attempts, failure_code,
                    COALESCE(finished_at, run_at) AS occurred_at,
                    payload->>'jobKind' AS job_kind
               FROM moss_queue.jobs
              WHERE actor_user_id = $1
                AND COALESCE(finished_at, run_at) >= $2
                AND ($3::text IS NULL OR queue LIKE $3 ESCAPE '\\')
              ORDER BY COALESCE(finished_at, run_at) DESC, id DESC
              LIMIT $4",
            &[&actor, &since, &prefix_pattern, &fetch_limit],
        )
        .await
        .map_err(|_| "Could not read job history.".to_owned())?;

    let summary_rows = cx
        .db()
        .query(
            "SELECT queue,
                    max(finished_at) FILTER (WHERE state = 'completed') AS last_success,
                    max(COALESCE(finished_at, run_at)) FILTER (WHERE state = 'failed') AS last_failure,
                    count(*) FILTER (WHERE state = 'failed' AND COALESCE(finished_at, run_at) >= $2) AS failed_recent,
                    count(*) FILTER (
                        WHERE (state = 'running' AND lease_until IS NOT NULL AND lease_until < clock_timestamp())
                           OR (state = 'pending' AND run_at < $3)
                    ) AS stuck_count,
                    count(*) FILTER (WHERE state = 'running') AS active_count
               FROM moss_queue.jobs
              WHERE actor_user_id = $1
                AND ($4::text IS NULL OR queue LIKE $4 ESCAPE '\\')
              GROUP BY queue
              ORDER BY failed_recent DESC, queue ASC
              LIMIT $5",
            &[&actor, &since, &stuck_cutoff, &prefix_pattern, &fetch_limit],
        )
        .await
        .map_err(|_| "Could not read job summaries.".to_owned())?;

    let _ = cx.commit().await;

    let truncated = recent_rows.len() as i64 > limit || summary_rows.len() as i64 > limit;

    let recent: Vec<Value> = recent_rows
        .iter()
        .take(limit as usize)
        .map(|row| {
            let queue: String = row.get(0);
            let state: String = row.get(1);
            let attempts: i32 = row.get(2);
            let failure_code: Option<String> = row.get(3);
            let occurred_at: DateTime<Utc> = row.get(4);
            let job_kind: Option<String> = row.get(5);
            let error_label =
                failure_code
                    .as_deref()
                    .map(safe_label)
                    .or_else(|| match state.as_str() {
                        "failed" => Some("failed".to_owned()),
                        "cancelled" => Some("cancelled".to_owned()),
                        _ => None,
                    });
            json!({
                "occurredAt": iso(Some(occurred_at)),
                "queue": safe_label(&queue),
                "state": safe_label(&state),
                "attempts": attempts,
                "kind": job_kind.as_deref().map(safe_label),
                "errorLabel": error_label,
            })
        })
        .collect();

    let summaries: Vec<Value> = summary_rows
        .iter()
        .take(limit as usize)
        .map(|row| {
            let queue: String = row.get(0);
            let last_success: Option<DateTime<Utc>> = row.get(1);
            let last_failure: Option<DateTime<Utc>> = row.get(2);
            let failed_recent: i64 = row.get(3);
            let stuck_count: i64 = row.get(4);
            let active_count: i64 = row.get(5);
            json!({
                "queue": safe_label(&queue),
                "lastSuccessAt": iso(last_success),
                "lastFailureAt": iso(last_failure),
                "failedRecent": failed_recent,
                "stuckCount": stuck_count,
                "activeCount": active_count,
            })
        })
        .collect();

    Ok(finalize_json(json!({
        "ok": true,
        "observedAt": iso(Some(Utc::now())),
        "recent": recent,
        "summaries": summaries,
        "truncated": truncated,
    })))
}

/// Reads the asking person's own recent errors (`app.moss_error_log`) and failed action audit
/// entries (`app.moss_action_audit_log`), strictly owner-only under RLS.
pub async fn read_recent_errors(
    database: &Database,
    access: &AccessContext,
    args: &Value,
) -> Result<String, String> {
    let limit = clamp_limit(args);
    let since = clamp_since(args);
    let feature = opt_filter(args, "feature");
    let actor = access.actor_user_id();

    let cx = DataContext::open(database, access)
        .await
        .map_err(|_| "Error history is unavailable right now.".to_owned())?;

    let fetch_limit = limit + 1;
    let error_rows = cx
        .db()
        .query(
            "SELECT occurred_at, feature, operation, error_category, retryable, user_message, request_id
               FROM app.moss_error_log
              WHERE owner_user_id = $1
                AND occurred_at >= $2
                AND ($3::text IS NULL OR feature = $3)
              ORDER BY occurred_at DESC, id DESC
              LIMIT $4",
            &[&actor, &since, &feature, &fetch_limit],
        )
        .await
        .map_err(|_| "Could not read recent errors.".to_owned())?;

    let action_rows = cx
        .db()
        .query(
            "SELECT occurred_at, tool_module_id, tool_name, action_kind, approval_mode, outcome, error_class, request_id
               FROM app.moss_action_audit_log
              WHERE owner_user_id = $1
                AND occurred_at >= $2
                AND outcome IN ('failed', 'denied', 'cancelled')
                AND ($3::text IS NULL OR tool_module_id = $3)
              ORDER BY occurred_at DESC, id DESC
              LIMIT $4",
            &[&actor, &since, &feature, &fetch_limit],
        )
        .await
        .map_err(|_| "Could not read recent failed actions.".to_owned())?;

    let _ = cx.commit().await;

    let truncated = error_rows.len() as i64 > limit || action_rows.len() as i64 > limit;

    let errors: Vec<Value> = error_rows
        .iter()
        .take(limit as usize)
        .map(|row| {
            let occurred_at: DateTime<Utc> = row.get(0);
            let feat: String = row.get(1);
            let operation: String = row.get(2);
            let error_category: String = row.get(3);
            let retryable: bool = row.get(4);
            let user_message: String = row.get(5);
            let request_id: Option<String> = row.get(6);
            json!({
                "occurredAt": iso(Some(occurred_at)),
                "feature": safe_label(&feat),
                "operation": safe_label(&operation),
                "errorCategory": safe_label(&error_category),
                "retryable": retryable,
                "userMessage": safe_message(&user_message),
                "requestId": request_id.as_deref().map(safe_label),
            })
        })
        .collect();

    let failed_actions: Vec<Value> = action_rows
        .iter()
        .take(limit as usize)
        .map(|row| {
            let occurred_at: DateTime<Utc> = row.get(0);
            let module_id: String = row.get(1);
            let tool_name: String = row.get(2);
            let action_kind: String = row.get(3);
            let approval_mode: String = row.get(4);
            let outcome: String = row.get(5);
            let error_class: Option<String> = row.get(6);
            let request_id: Option<String> = row.get(7);
            json!({
                "occurredAt": iso(Some(occurred_at)),
                "module": safe_label(&module_id),
                "tool": safe_label(&tool_name),
                "actionKind": safe_label(&action_kind),
                "approvalMode": safe_label(&approval_mode),
                "outcome": safe_label(&outcome),
                "errorClass": error_class.as_deref().map(safe_label),
                "requestId": request_id.as_deref().map(safe_label),
            })
        })
        .collect();

    Ok(finalize_json(json!({
        "ok": true,
        "observedAt": iso(Some(Utc::now())),
        "errors": errors,
        "failedActions": failed_actions,
        "truncated": truncated,
    })))
}

/// Reads health, sync timing, and fixed error labels for the asking person's own connected
/// accounts. Never selects `encrypted_secret` or echoes raw stored error text.
pub async fn read_connection_health(
    database: &Database,
    access: &AccessContext,
    args: &Value,
) -> Result<String, String> {
    let limit = clamp_limit(args);
    let provider = opt_filter(args, "provider");
    let actor = access.actor_user_id();

    let cx = DataContext::open(database, access)
        .await
        .map_err(|_| "Connection health is unavailable right now.".to_owned())?;

    let fetch_limit = limit + 1;
    let rows = cx
        .db()
        .query(
            "SELECT a.id::text, a.provider_id, d.display_name, a.status::text, a.revoked_at,
                    a.last_sync_started_at, a.last_sync_finished_at, a.last_sync_status,
                    a.last_sync_error, a.previous_sync
               FROM app.connector_accounts a
               JOIN app.connector_definitions d ON d.provider_id = a.provider_id
              WHERE a.owner_user_id = $1
                AND ($2::text IS NULL OR a.provider_id = $2)
              ORDER BY a.created_at DESC, a.id
              LIMIT $3",
            &[&actor, &provider, &fetch_limit],
        )
        .await
        .map_err(|_| "Could not read connection health.".to_owned())?;

    let truncated = rows.len() as i64 > limit;
    let mut items = Vec::new();
    for row in rows.iter().take(limit as usize) {
        let account_id: String = row.get(0);
        let provider_id: String = row.get(1);
        let display_name: String = row.get(2);
        let account_status: String = row.get(3);
        let revoked_at: Option<DateTime<Utc>> = row.get(4);
        let last_started: Option<DateTime<Utc>> = row.get(5);
        let last_finished: Option<DateTime<Utc>> = row.get(6);
        let last_sync_status: Option<String> = row.get(7);
        let last_sync_error: Option<String> = row.get(8);
        let previous_sync: Option<Value> = row.get(9);

        if revoked_at.is_some() || account_status == "revoked" {
            items.push(json!({
                "provider": safe_label(&provider_id),
                "displayName": safe_label(&display_name),
                "accountId": safe_label(&account_id),
                "status": "revoked",
                "lastAttemptAt": iso(last_started),
                "lastGoodAt": Value::Null,
                "failureCount": 0,
                "errorLabel": "revoked",
            }));
            continue;
        }

        if provider_id == OUTLOOK_BROWSER_PROVIDER && account_status == "active" {
            let pref_key = format!("outlook_calendar_health:{account_id}");
            let pref_row = cx
                .db()
                .query_opt(
                    "SELECT value_json FROM app.preferences WHERE owner_user_id = $1 AND key = $2",
                    &[&actor, &pref_key],
                )
                .await
                .ok()
                .flatten();
            if let Some(health) = pref_row.map(|r| r.get::<_, Value>(0)) {
                let state = health["state"].as_str().unwrap_or("healthy");
                let failures = health["failures"].as_i64().unwrap_or(0);
                let (status, error_label) = outlook_labels(state, failures);
                let attempted = health["attemptedAt"]
                    .as_str()
                    .map(safe_label)
                    .or_else(|| iso(last_started));
                let last_good = health["lastCompleteAt"].as_str().map(safe_label);
                items.push(json!({
                    "provider": safe_label(&provider_id),
                    "displayName": safe_label(&display_name),
                    "accountId": safe_label(&account_id),
                    "status": status,
                    "lastAttemptAt": attempted,
                    "lastGoodAt": last_good,
                    "failureCount": failures.max(0),
                    "errorLabel": error_label,
                }));
                continue;
            }
        }

        let failed = last_sync_status.as_deref() == Some("failed");
        let status = if account_status == "error" {
            "error"
        } else {
            match last_sync_status.as_deref() {
                None => "never-synced",
                Some("success") => "healthy",
                Some("partial") => "sync-partial",
                _ => "sync-failed",
            }
        };
        let last_good = if last_sync_status.as_deref() == Some("success") {
            iso(last_finished)
        } else if previous_sync.as_ref().and_then(|v| v["status"].as_str()) == Some("success") {
            previous_sync
                .as_ref()
                .and_then(|v| v["finishedAt"].as_str())
                .map(safe_label)
        } else {
            None
        };
        let error_label = classify_sync_error_label(
            last_sync_error.as_deref(),
            failed,
            account_status == "error",
        );

        items.push(json!({
            "provider": safe_label(&provider_id),
            "displayName": safe_label(&display_name),
            "accountId": safe_label(&account_id),
            "status": status,
            "lastAttemptAt": iso(last_started.or(last_finished)),
            "lastGoodAt": last_good,
            "failureCount": if failed { 1 } else { 0 },
            "errorLabel": error_label,
        }));
    }

    let _ = cx.commit().await;

    Ok(finalize_json(json!({
        "ok": true,
        "observedAt": iso(Some(Utc::now())),
        "connections": items,
        "truncated": truncated,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use safety_core::db::RuntimeRole;
    use uuid::Uuid;

    #[test]
    fn sync_error_classifier_returns_fixed_labels_and_never_echoes_secrets() {
        let raw_secret = format!(
            "HTTP 401 unauthorized Bearer sk-ant-api03-{} for alice@private.example",
            "A".repeat(28)
        );
        let label = classify_sync_error_label(Some(&raw_secret), true, false);
        assert_eq!(label, Some("auth-failed"));
        assert!(!label.unwrap().contains("sk-ant"));
        assert!(!label.unwrap().contains("alice@private"));

        assert_eq!(
            classify_sync_error_label(Some("429 Too Many Requests"), true, false),
            Some("rate-limited")
        );
        assert_eq!(
            classify_sync_error_label(Some("request timed out after 30s"), true, false),
            Some("timeout")
        );
        assert_eq!(
            classify_sync_error_label(Some("unexpected private body dump"), true, false),
            Some("sync-error")
        );
        assert_eq!(classify_sync_error_label(None, false, false), None);
    }

    #[test]
    fn diagnostic_messages_redact_secrets_and_cap_size() {
        let secret = format!("sk-ant-api03-{}", "Z".repeat(28));
        let cleaned = safe_message(&format!(
            "Failed with Authorization: Bearer token1234567890abcdef and {secret}"
        ));
        assert!(!cleaned.contains("token1234567890abcdef"));
        assert!(!cleaned.contains(&secret));

        let huge = json!({
            "ok": true,
            "observedAt": "2026-12-16T00:00:00.000Z",
            "errors": (0..200).map(|i| json!({"msg": format!("entry-{i}-{}", "x".repeat(200))})).collect::<Vec<_>>()
        });
        let rendered = finalize_json(huge);
        assert!(rendered.len() <= MAX_DIAG_BYTES);
        let parsed: Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(parsed["truncated"], true);
    }

    #[test]
    fn outlook_health_mapping_matches_piece_one_labels() {
        assert_eq!(
            outlook_labels("partial", 2),
            ("partial", Some("scan-incomplete-or-helper-unreachable"))
        );
        assert_eq!(
            outlook_labels("partial", 0),
            ("partial", Some("scan-incomplete"))
        );
        assert_eq!(outlook_labels("stale", 0), ("stale", Some("stale")));
        assert_eq!(outlook_labels("healthy", 0), ("healthy", None));
    }

    /// Real Postgres cross-user isolation check (owner-only RLS applies even for instance admins).
    #[tokio::test]
    #[ignore = "requires JS48_APP_URL and JS48_MIGRATION_URL"]
    async fn diagnostics_never_show_another_persons_data_even_for_admins() {
        let app_url = std::env::var("JS48_APP_URL").expect("JS48_APP_URL");
        let mig_url = std::env::var("JS48_MIGRATION_URL").expect("JS48_MIGRATION_URL");

        let (root, conn) = tokio_postgres::connect(&mig_url, tokio_postgres::NoTls)
            .await
            .unwrap();
        tokio::spawn(async move {
            let _ = conn.await;
        });

        let admin_id = Uuid::new_v4();
        let member_id = Uuid::new_v4();
        root.execute(
            "INSERT INTO app.users(id, email, name, is_instance_admin) VALUES ($1, $2, 'Admin', true), ($3, $4, 'Member', false)",
            &[
                &admin_id,
                &format!("{admin_id}@example.test"),
                &member_id,
                &format!("{member_id}@example.test"),
            ],
        )
        .await
        .unwrap();

        let db = Database::connect(&app_url, 2, RuntimeRole::App)
            .await
            .unwrap();
        let admin_access = AccessContext::new(admin_id, Uuid::new_v4());
        let member_access = AccessContext::new(member_id, Uuid::new_v4());

        // Insert a job, an error, an action audit failure, and a connector account for BOTH users
        // under their own RLS-enforced DataContext, embedding distinct sentinels and secrets.
        let admin_job_id = Uuid::new_v4();
        let member_job_id = Uuid::new_v4();
        let admin_conn_id = Uuid::new_v4();
        let member_conn_id = Uuid::new_v4();
        let member_secret_internal = format!("member secret sk-ant-api03-{}", "A".repeat(28));

        for (
            access,
            owner,
            jid,
            queue,
            err_msg,
            err_int,
            tool_name,
            cid,
            provider,
            enc_secret,
            sync_err,
        ) in [
            (
                &admin_access,
                admin_id,
                admin_job_id,
                "chat.admin-only-queue",
                "Admin calendar failed",
                "admin internal",
                "admin_tool",
                admin_conn_id,
                "google-calendar",
                r#"{"ciphertext":"ADMIN_SECRET_SENTINEL"}"#,
                "401 invalid_grant ADMIN_RAW_SECRET",
            ),
            (
                &member_access,
                member_id,
                member_job_id,
                "chat.member-secret-queue",
                "MEMBER_PRIVATE_ERROR_SENTINEL",
                member_secret_internal.as_str(),
                "MEMBER_PRIVATE_TOOL_SENTINEL",
                member_conn_id,
                "google-email",
                r#"{"ciphertext":"MEMBER_SECRET_SENTINEL"}"#,
                "401 invalid_grant MEMBER_RAW_SECRET",
            ),
        ] {
            let cx = DataContext::open(&db, access).await.unwrap();
            cx.db()
                .execute(
                    "INSERT INTO moss_queue.jobs(id, actor_user_id, queue, idempotency_key, payload, state, run_at, attempts, retry_limit, retry_delay_seconds, retry_backoff, lease_seconds)
                     VALUES ($1, $2, $3, $4, $5, 'failed', now(), 1, 0, 60, false, 60)",
                    &[
                        &jid,
                        &owner,
                        &queue,
                        &Uuid::new_v4(),
                        &json!({"actorUserId": owner, "jobKind": queue}),
                    ],
                )
                .await
                .unwrap();
            cx.db()
                .execute(
                    "INSERT INTO app.moss_error_log(id, owner_user_id, feature, operation, error_category, retryable, user_message, internal_summary)
                     VALUES ($1, $2, 'calendar', 'sync', 'timeout', true, $3, $4)",
                    &[&Uuid::new_v4(), &owner, &err_msg, &err_int],
                )
                .await
                .unwrap();
            cx.db()
                .execute(
                    "INSERT INTO app.moss_action_audit_log(id, owner_user_id, tool_module_id, tool_name, action_kind, approval_mode, outcome, error_class)
                     VALUES ($1, $2, 'tasks', $3, 'write', 'auto', 'failed', 'timeout')",
                    &[&Uuid::new_v4(), &owner, &tool_name],
                )
                .await
                .unwrap();
            let enc_json: Value = serde_json::from_str(enc_secret).unwrap();
            cx.db()
                .execute(
                    "INSERT INTO app.connector_accounts(id, provider_id, owner_user_id, scopes, status, encrypted_secret, last_sync_status, last_sync_error)
                     VALUES ($1, $2, $3, ARRAY[]::text[], 'active', $4, 'failed', $5)",
                    &[&cid, &provider, &owner, &enc_json, &sync_err],
                )
                .await
                .unwrap();
            cx.commit().await.unwrap();
        }

        // Even an instance admin MUST NOT see any of the member's jobs, errors, actions, or connections.
        let admin_jobs = read_job_history(&db, &admin_access, &json!({}))
            .await
            .unwrap();
        assert!(admin_jobs.contains("chat.admin-only-queue"), "{admin_jobs}");
        assert!(
            !admin_jobs.contains("chat.member-secret-queue"),
            "{admin_jobs}"
        );

        let admin_errors = read_recent_errors(&db, &admin_access, &json!({}))
            .await
            .unwrap();
        assert!(
            admin_errors.contains("Admin calendar failed"),
            "{admin_errors}"
        );
        assert!(
            !admin_errors.contains("MEMBER_PRIVATE_ERROR_SENTINEL"),
            "{admin_errors}"
        );
        assert!(
            !admin_errors.contains("MEMBER_PRIVATE_TOOL_SENTINEL"),
            "{admin_errors}"
        );

        let admin_conns = read_connection_health(&db, &admin_access, &json!({}))
            .await
            .unwrap();
        assert!(
            admin_conns.contains(&admin_conn_id.to_string()),
            "{admin_conns}"
        );
        assert!(
            !admin_conns.contains(&member_conn_id.to_string()),
            "{admin_conns}"
        );
        assert!(
            !admin_conns.contains("ADMIN_SECRET_SENTINEL"),
            "{admin_conns}"
        );
        assert!(
            !admin_conns.contains("MEMBER_SECRET_SENTINEL"),
            "{admin_conns}"
        );
        assert!(!admin_conns.contains("ADMIN_RAW_SECRET"), "{admin_conns}");
        assert!(admin_conns.contains("\"auth-failed\""), "{admin_conns}");

        // Member sees only their own rows, never the admin's.
        let member_jobs = read_job_history(&db, &member_access, &json!({}))
            .await
            .unwrap();
        assert!(
            member_jobs.contains("chat.member-secret-queue"),
            "{member_jobs}"
        );
        assert!(
            !member_jobs.contains("chat.admin-only-queue"),
            "{member_jobs}"
        );

        let member_conns = read_connection_health(&db, &member_access, &json!({}))
            .await
            .unwrap();
        assert!(
            member_conns.contains(&member_conn_id.to_string()),
            "{member_conns}"
        );
        assert!(
            !member_conns.contains(&admin_conn_id.to_string()),
            "{member_conns}"
        );
        assert!(
            !member_conns.contains("MEMBER_SECRET_SENTINEL"),
            "{member_conns}"
        );
        assert!(
            !member_conns.contains("MEMBER_RAW_SECRET"),
            "{member_conns}"
        );

        // Prove PostgreSQL RLS itself blocks cross-user rows EVEN WITHOUT any explicit WHERE
        // owner_user_id / actor_user_id filter in SQL, including for an instance admin.
        let cx = DataContext::open(&db, &admin_access).await.unwrap();
        let unfiltered_jobs: Vec<String> = cx
            .db()
            .query(
                "SELECT queue FROM moss_queue.jobs WHERE id IN ($1, $2)",
                &[&admin_job_id, &member_job_id],
            )
            .await
            .unwrap()
            .into_iter()
            .map(|r| r.get(0))
            .collect();
        assert_eq!(unfiltered_jobs, vec!["chat.admin-only-queue"]);

        let unfiltered_errors: Vec<String> = cx
            .db()
            .query("SELECT user_message FROM app.moss_error_log WHERE feature = 'calendar' AND user_message IN ('Admin calendar failed', 'MEMBER_PRIVATE_ERROR_SENTINEL')", &[])
            .await
            .unwrap()
            .into_iter()
            .map(|r| r.get(0))
            .collect();
        assert_eq!(unfiltered_errors, vec!["Admin calendar failed"]);

        let unfiltered_actions: Vec<String> = cx
            .db()
            .query("SELECT tool_name FROM app.moss_action_audit_log WHERE tool_name IN ('admin_tool', 'MEMBER_PRIVATE_TOOL_SENTINEL')", &[])
            .await
            .unwrap()
            .into_iter()
            .map(|r| r.get(0))
            .collect();
        assert_eq!(unfiltered_actions, vec!["admin_tool"]);

        let unfiltered_conns: Vec<Uuid> = cx
            .db()
            .query(
                "SELECT id FROM app.connector_accounts WHERE id IN ($1, $2)",
                &[&admin_conn_id, &member_conn_id],
            )
            .await
            .unwrap()
            .into_iter()
            .map(|r| r.get(0))
            .collect();
        assert_eq!(unfiltered_conns, vec![admin_conn_id]);
        cx.commit().await.unwrap();

        // Clean up inserted test rows and users.
        let _ = root
            .execute(
                "DELETE FROM moss_queue.jobs WHERE id IN ($1, $2)",
                &[&admin_job_id, &member_job_id],
            )
            .await;
        let _ = root
            .execute(
                "DELETE FROM app.users WHERE id IN ($1, $2)",
                &[&admin_id, &member_id],
            )
            .await;
    }
}
