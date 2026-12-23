//! On-arrival email chat alerts and alert settings (toggle + quiet hours).
//! Important newly understood emails become one short message from Moss in the owner's Main
//! chat, grouped when several arrive together, respecting quiet hours and marking each alerted
//! message with `signals.alertedAt` in the same transaction so no message is raised twice.
use anyhow::{bail, Result};
use chrono::{DateTime, SecondsFormat, Utc};
use moss_chat_store as chat_store;
use moss_module_host::{quiet_hours, quiet_hours_write};
use safety_core::db::DataContext;
use serde_json::{json, Value};
use std::collections::HashSet;
use uuid::Uuid;

pub const ALERTS_ENABLED: &str = "email.alerts_enabled";
const DEFAULT_QUIET_START: &str = "22:00";
const DEFAULT_QUIET_END: &str = "07:00";
const MIN_CONFIDENCE: f64 = 0.70;
const ALERT_WINDOW_HOURS: i32 = 24;
const MAX_ITEMS_SHOWN: usize = 5;
const ARRIVAL_CHANNEL: &str = "moss_chat_reminder_arrival";

/// Queues the normal chat phone & desktop notification after a Main-chat email alert commits.
pub trait AlertNotifyQueue: Send + Sync {
    fn notify(&self, owner: Uuid, message: Uuid) -> Result<()>;
}

/// Outcome of processing un-alerted important emails inside one transaction.
pub struct AlertResult {
    pub response: Value,
    pub posted_message: Option<Uuid>,
}

fn addr(x: &str) -> String {
    format!("lower(coalesce((regexp_match({x}, '<([^>]+)>'))[1], btrim({x})))")
}

/// Reads whether email alerts in chat are enabled (default `true`).
pub async fn alerts_enabled(cx: &DataContext) -> Result<bool> {
    let row = cx
        .db()
        .query_opt(
            "SELECT value_json FROM app.preferences WHERE owner_user_id = app.current_actor_user_id() AND key = $1",
            &[&ALERTS_ENABLED],
        )
        .await?;
    Ok(row.is_none_or(|r| r.get::<_, Value>(0) != json!(false)))
}

/// Reads email alert toggle and canonical account quiet hours.
pub async fn read_settings(cx: &DataContext) -> Result<Value> {
    let enabled = alerts_enabled(cx).await?;
    let q = quiet_hours_write::read(cx)
        .await
        .map_err(|e| anyhow::anyhow!("Quiet hours unavailable: {e:?}"))?;
    let auth = q.authority();
    let (qh_enabled, start, end) = match auth.effective {
        Some(s) => (s.enabled, s.start, s.end),
        None => (false, DEFAULT_QUIET_START.into(), DEFAULT_QUIET_END.into()),
    };
    Ok(json!({
        "enabled": enabled,
        "quietHours": {
            "enabled": qh_enabled,
            "start": start,
            "end": end,
        }
    }))
}

/// Updates email alert toggle and/or canonical account quiet hours, returning the saved settings.
pub async fn write_settings(cx: &DataContext, p: &Value) -> Result<Value> {
    if let Some(enabled) = p.get("enabled") {
        let Some(flag) = enabled.as_bool() else {
            bail!("Invalid email alert toggle");
        };
        cx.db()
            .execute(
                "INSERT INTO app.preferences (owner_user_id, key, value_json, updated_at)
                 VALUES (app.current_actor_user_id(), $1, $2, now())
                 ON CONFLICT (owner_user_id, key) DO UPDATE
                   SET value_json = EXCLUDED.value_json,
                       revision = app.preferences.revision + 1,
                       updated_at = EXCLUDED.updated_at",
                &[&ALERTS_ENABLED, &json!(flag)],
            )
            .await?;
    }
    if let Some(qh) = p.get("quietHours") {
        let Some(obj) = qh.as_object() else {
            bail!("Invalid quiet hours");
        };
        let mut patch = serde_json::Map::new();
        if let Some(v) = obj.get("enabled") {
            patch.insert("enabled".into(), v.clone());
        }
        if let Some(v) = obj.get("start") {
            patch.insert("startLocalTime".into(), v.clone());
        }
        if let Some(v) = obj.get("end") {
            patch.insert("endLocalTime".into(), v.clone());
        }
        if !patch.is_empty() {
            quiet_hours_write::apply_legacy_patch(cx, &Value::Object(patch))
                .await
                .map_err(|e| anyhow::anyhow!("Invalid quiet hours: {e:?}"))?;
        }
    }
    read_settings(cx).await
}

/// Returns the UTC instant when quiet hours end if the owner is inside quiet hours right now.
async fn quiet_release(cx: &DataContext, actor: Uuid) -> Result<Option<DateTime<Utc>>> {
    let Some(w) = quiet_hours::window(cx, actor).await? else {
        return Ok(None);
    };
    let row = cx
        .db()
        .query_one(
            "WITH win AS (SELECT $1::text AS zone, $2::text::time AS s, $3::text::time AS e),
             here AS (SELECT date_trunc('minute', now() AT TIME ZONE zone) AS l, s, e FROM win)
             SELECT CASE WHEN s = e THEN NULL
                    WHEN CASE WHEN s >= e THEN l::time >= s OR l::time < e ELSE l::time >= s AND l::time < e END
                    THEN ((l::date + CASE WHEN e <= l::time THEN 1 ELSE 0 END) + e) AT TIME ZONE (SELECT zone FROM win) END
               FROM here",
            &[&w.zone, &w.start, &w.end],
        )
        .await?;
    Ok(row.get::<_, Option<DateTime<Utc>>>(0))
}

struct Candidate {
    id: Uuid,
    sender: String,
    subject: String,
    summary: Option<String>,
    category: String,
    thread_key: String,
}

fn sender_display(sender: &str) -> String {
    let trimmed = sender.trim();
    if let Some(lt) = trimmed.find('<') {
        let name = trimmed[..lt].trim().trim_matches('"').trim();
        if !name.is_empty() {
            return name.chars().take(60).collect();
        }
        let addr = trimmed[lt + 1..].trim_end_matches('>').trim();
        if !addr.is_empty() {
            return addr.chars().take(60).collect();
        }
    }
    if trimmed.is_empty() {
        "Someone".into()
    } else {
        trimmed.chars().take(60).collect()
    }
}

fn clean_inline(text: &str, max: usize) -> String {
    let collapsed: String = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut out: String = collapsed.chars().take(max).collect();
    if collapsed.chars().count() > max {
        out.push('…');
    }
    out
}

fn category_hint(category: &str) -> &'static str {
    match category {
        "needs_reply" => "needs a reply",
        "needs_action" => "needs action",
        "time_sensitive_info" => "time-sensitive",
        _ => "looks important",
    }
}

fn format_chat_body(items: &[&Candidate]) -> String {
    if items.len() == 1 {
        let m = items[0];
        let who = sender_display(&m.sender);
        let subj = clean_inline(&m.subject, 100);
        let title = if subj.is_empty() {
            format!("Important email from {who}")
        } else {
            format!("Important email from {who}: \"{subj}\"")
        };
        let detail = m
            .summary
            .as_deref()
            .map(|s| clean_inline(s, 180))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("It {}.", category_hint(&m.category)));
        return format!("{title}. {detail}");
    }
    let mut lines = Vec::with_capacity(items.len().min(MAX_ITEMS_SHOWN) + 2);
    lines.push(format!("You have {} important emails:", items.len()));
    for m in items.iter().take(MAX_ITEMS_SHOWN) {
        let who = sender_display(&m.sender);
        let subj = clean_inline(&m.subject, 80);
        let detail = m
            .summary
            .as_deref()
            .map(|s| clean_inline(s, 100))
            .filter(|s| !s.is_empty());
        let line = match (subj.is_empty(), detail) {
            (false, Some(d)) => format!("- {who}: \"{subj}\" — {d}"),
            (false, None) => format!("- {who}: \"{subj}\" ({})", category_hint(&m.category)),
            (true, Some(d)) => format!("- {who} — {d}"),
            (true, None) => format!("- {who} ({})", category_hint(&m.category)),
        };
        lines.push(line);
    }
    if items.len() > MAX_ITEMS_SHOWN {
        lines.push(format!("…and {} more.", items.len() - MAX_ITEMS_SHOWN));
    }
    lines.join("\n")
}

/// Metadata-light push body (sender name only, never email body excerpt).
fn format_push_body(items: &[&Candidate]) -> String {
    if items.len() == 1 {
        let who = sender_display(&items[0].sender);
        format!("Important email from {who}")
    } else {
        format!("{} important emails need your attention", items.len())
    }
}

/// Checks un-alerted important messages from the last 24h, respects alert toggle & quiet hours,
/// posts one grouped Main-chat message, and stamps `signals.alertedAt` in the same transaction.
pub async fn process_alerts(cx: &DataContext, actor: Uuid) -> Result<AlertResult> {
    // Serialize alert delivery per owner so concurrent syncs never double-post.
    cx.db()
        .execute(
            "SELECT pg_advisory_xact_lock(hashtextextended('email:chat-alert:' || app.current_actor_user_id()::text, 0))",
            &[],
        )
        .await?;

    if !alerts_enabled(cx).await? {
        return Ok(AlertResult {
            response: json!({"outcome": "disabled"}),
            posted_message: None,
        });
    }

    let recipient = addr("r");
    let sender_t = addr("t.sender");
    let has_suppression: bool = cx
        .db()
        .query_one(
            "SELECT to_regclass('app.email_action_suppression') IS NOT NULL",
            &[],
        )
        .await?
        .get(0);
    let suppression_clause = if has_suppression {
        "AND NOT EXISTS (
           SELECT 1 FROM app.email_action_suppression s
           WHERE s.owner_user_id = (SELECT id FROM me)
             AND s.dismissal_count >= 2
             AND lower(btrim(coalesce(m.subject, ''))) = lower(btrim(s.subject_signature)))"
    } else {
        ""
    };

    let sql = format!(
        "WITH me AS (SELECT app.current_actor_user_id() AS id),
         recent AS (
           SELECT id, recipients FROM app.email_messages
           WHERE owner_user_id = (SELECT id FROM me)
           ORDER BY received_at DESC, id LIMIT 500),
         counts AS (
           SELECT {recipient} AS a, count(DISTINCT x.id) AS n
           FROM recent x, unnest(x.recipients) AS r GROUP BY 1),
         own AS (
           SELECT COALESCE(array_agg(a ORDER BY a), '{{}}') AS list FROM counts
           WHERE n >= GREATEST((SELECT count(*) FROM recent) * 0.2,
                               (SELECT COALESCE(max(n), 0) FROM counts) * 0.8))
         SELECT m.id,
                COALESCE(m.sender, ''),
                COALESCE(m.subject, ''),
                m.summary,
                COALESCE(m.signals->'actionability'->>'category',
                         CASE WHEN COALESCE(m.signals->>'pendingJudgement', '') = 'true'
                              THEN 'time_sensitive_info' ELSE '' END) AS category,
                COALESCE(
                  NULLIF(btrim(m.external_metadata->>'threadId'), ''),
                  NULLIF(btrim(m.external_metadata->>'messageId', '<> '), ''),
                  m.id::text
                ) AS thread_key
         FROM app.email_messages m
         WHERE m.owner_user_id = (SELECT id FROM me)
           AND m.received_at >= now() - make_interval(hours => $1)
           AND NOT (m.signals ? 'alertedAt')
           AND NOT (m.signals ? 'skipped')
           AND (
             m.signals->'actionability'->>'category' IN ('needs_reply', 'needs_action', 'time_sensitive_info')
             OR COALESCE(m.signals->>'pendingJudgement', '') = 'true'
           )
           AND COALESCE((m.signals->>'confidence')::double precision, 0) >= $2
           AND COALESCE((
             SELECT {sender_t} FROM app.email_messages t
             WHERE t.owner_user_id = (SELECT id FROM me)
               AND (t.id = m.id
                 OR btrim(t.external_metadata->>'messageId', '<> ') = ANY(ARRAY(
                      SELECT btrim(v, '<> ') FROM jsonb_array_elements_text(
                        CASE WHEN jsonb_typeof(m.external_metadata->'references') = 'array'
                             THEN m.external_metadata->'references' ELSE '[]'::jsonb END) v))
                 OR btrim(m.external_metadata->>'messageId', '<> ') = ANY(ARRAY(
                      SELECT btrim(v, '<> ') FROM jsonb_array_elements_text(
                        CASE WHEN jsonb_typeof(t.external_metadata->'references') = 'array'
                             THEN t.external_metadata->'references' ELSE '[]'::jsonb END) v)))
             ORDER BY t.received_at DESC, t.id LIMIT 1), '') <> ALL(ARRAY(SELECT unnest(list) FROM own))
           {suppression_clause}
         ORDER BY m.received_at DESC, m.id
         LIMIT 50",
    );

    let rows = cx
        .db()
        .query(&sql, &[&ALERT_WINDOW_HOURS, &MIN_CONFIDENCE])
        .await?;
    if rows.is_empty() {
        // Recover any recent Main-chat email alert whose post-commit notify enqueue failed.
        let unnotified: Option<Uuid> = cx
            .db()
            .query_opt(
                "SELECT m.id FROM app.chat_messages m
                  WHERE m.owner_user_id = app.current_actor_user_id()
                    AND m.role = 'assistant'
                    AND m.status = 'stored'
                    AND m.model_metadata->'origin'->>'kind' = 'email_alert'
                    AND m.created_at >= now() - make_interval(hours => $1)
                    AND NOT EXISTS (
                      SELECT 1 FROM app.notifications n
                       WHERE n.recipient_user_id = app.current_actor_user_id()
                         AND n.module_id = 'chat'
                         AND n.event_key = 'email-alert:' || m.id::text
                    )
                  ORDER BY m.created_at DESC
                  LIMIT 1",
                &[&ALERT_WINDOW_HOURS],
            )
            .await?
            .map(|r| r.get(0));
        return Ok(AlertResult {
            response: json!({"outcome": "none"}),
            posted_message: unnotified,
        });
    }

    if let Some(release_at) = quiet_release(cx, actor).await? {
        return Ok(AlertResult {
            response: json!({
                "outcome": "deferred",
                "releaseAt": release_at.to_rfc3339_opts(SecondsFormat::Secs, true),
                "count": rows.len(),
            }),
            posted_message: None,
        });
    }

    let candidates: Vec<Candidate> = rows
        .iter()
        .map(|r| Candidate {
            id: r.get(0),
            sender: r.get(1),
            subject: r.get(2),
            summary: r.get(3),
            category: r.get(4),
            thread_key: r.get(5),
        })
        .collect();

    let all_ids: Vec<Uuid> = candidates.iter().map(|c| c.id).collect();
    let all_ids_str: Vec<String> = all_ids.iter().map(Uuid::to_string).collect();

    // Deduplicate by thread for display while marking every matched message as alerted.
    let mut seen_threads = HashSet::new();
    let grouped: Vec<&Candidate> = candidates
        .iter()
        .filter(|c| seen_threads.insert(c.thread_key.clone()))
        .collect();

    let body = format_chat_body(&grouped);
    let push_body = format_push_body(&grouped);
    let thread = chat_store::ensure_main(cx.db()).await?;
    let message_id = Uuid::new_v4();
    let origin = json!({
        "origin": {
            "version": 1,
            "kind": "email_alert",
            "count": grouped.len(),
            "messageIds": all_ids_str,
            "pushBody": push_body,
        }
    });
    chat_store::insert_assistant_message(cx.db(), thread, message_id, &body, Some(&origin), None)
        .await?;
    // Mark the conversation as holding outside mail content so YOLO policy and memory recall
    // treat the thread as tainted (matching chat_provenance::OutsideSource::Mail).
    cx.db()
        .execute(
            "INSERT INTO app.chat_conversation_provenance
               (thread_id, owner_user_id, tainted_at, first_admission_path)
             VALUES ($1, app.current_actor_user_id(), now(), 'module.email')
             ON CONFLICT (thread_id) DO UPDATE
               SET tainted_at = EXCLUDED.tainted_at,
                   first_admission_path = EXCLUDED.first_admission_path
             WHERE app.chat_conversation_provenance.tainted_at IS NULL",
            &[&thread],
        )
        .await?;
    chat_store::notify_arrival(cx.db(), ARRIVAL_CHANNEL, actor, thread, message_id).await?;

    let alerted_at = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    cx.db()
        .execute(
            "UPDATE app.email_messages
                SET signals = COALESCE(signals, '{}'::jsonb) || jsonb_build_object('alertedAt', $2::text),
                    updated_at = now()
              WHERE id = ANY($1) AND owner_user_id = app.current_actor_user_id()",
            &[&all_ids, &alerted_at],
        )
        .await?;

    Ok(AlertResult {
        response: json!({
            "outcome": "posted",
            "count": grouped.len(),
            "messageId": message_id.to_string(),
        }),
        posted_message: Some(message_id),
    })
}
