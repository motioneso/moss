//! The proactive scan inside the app: the Tasks reader, the refresh queue sink and the
//! schedule reconcile.
//!
//! The Tasks reader reaches tasks only through the Tasks module's public `listDriftTasks` call.
//! It never reads the tasks tables.

use std::sync::{Arc, OnceLock};

use async_trait::async_trait;
use moss_host_jobs::proactive_scan::{Hints, ProviderInput, ProviderOutput, Signal, SignalProvider};
use moss_module_host::proactive_cards::{self, ScanSink};
use moss_platform_jobs::Queue;
use safety_core::{
    access::AccessContext,
    db::{DataContext, Database},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::modules::Slot;

/// Sources this server can scan. Calendar, notes and email join here when their readers exist.
pub const REGISTERED: [&str; 1] = ["tasks"];

/// Sends a refresh's scans to the real job queue once the app has started it.
pub struct QueueSink(pub &'static OnceLock<Arc<Queue>>);

#[async_trait]
impl ScanSink for QueueSink {
    async fn enqueue(&self, actor: Uuid, source: &str, reason: &str, key: &str) -> Result<bool, String> {
        let Some(queue) = self.0.get() else { return Ok(false) };
        moss_host_jobs::proactive_scan::enqueue_scan(queue, actor, source, reason, key)
            .await
            .map(|_| true)
            .map_err(|e| format!("{e:?}"))
    }
}

/// Saves or removes this person's 30-minute scan schedules to match their proactive settings.
pub async fn reconcile(app: &Database, queue: &Queue, actor: Uuid) {
    let Ok(cx) = DataContext::open(app, &AccessContext::new(actor, Uuid::new_v4())).await else {
        eprintln!("moss-server: proactive schedule not saved: database unavailable");
        return;
    };
    let mut on = Vec::new();
    for source in REGISTERED {
        if proactive_cards::source_on(&cx, source).await.unwrap_or(false) {
            on.push(source);
        }
    }
    if cx.commit().await.is_err() {
        eprintln!("moss-server: proactive schedule not saved: settings read failed");
        return;
    }
    if let Err(error) =
        moss_host_jobs::proactive_scan::reconcile_schedules(queue, actor, &|s| on.contains(&s), &REGISTERED).await
    {
        eprintln!("moss-server: proactive schedule not saved: {error:?}");
    }
}

fn hash(id: &str) -> String {
    format!("{:x}", Sha256::digest(id.as_bytes()))[..16].to_owned()
}

pub struct TasksSignals {
    pub modules: Slot,
    pub app: Database,
}

impl TasksSignals {
    /// The date as the owner's settings show it, for example "Dec 7, 2026".
    async fn day(&self, cx: &DataContext, instant: &str, zone: &str) -> Result<String, String> {
        cx.db()
            .query_one("SELECT to_char($1::text::timestamptz AT TIME ZONE $2, 'Mon FMDD, YYYY')", &[&instant, &zone])
            .await
            .map(|r| r.get(0))
            .map_err(|_| "DatabaseError".to_owned())
    }
}

#[async_trait]
impl SignalProvider for TasksSignals {
    async fn collect(&self, input: &ProviderInput) -> Result<ProviderOutput, String> {
        let application = self
            .modules
            .lock()
            .ok()
            .and_then(|slot| slot.as_ref().map(|m| m.application.clone()))
            .ok_or("ModulesUnavailable")?;
        let access = AccessContext::new(input.owner, Uuid::new_v4());
        let reply = tokio::task::spawn_blocking(move || {
            application.installer.call("tasks", access, "api", r#"{"name":"listDriftTasks","parameters":{}}"#)
        })
        .await
        .map_err(|_| "JoinError")?
        .map_err(|_| "TasksCallFailed")?;
        let reply: Value = serde_json::from_str(&reply).map_err(|_| "TasksReplyInvalid")?;

        let cx = DataContext::open(&self.app, &AccessContext::new(input.owner, Uuid::new_v4()))
            .await
            .map_err(|_| "DatabaseError")?;
        let mut signals: Vec<Signal> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (list, prefix) in [("overdue", "overdue"), ("atRisk", "at-risk")] {
            for task in reply[list].as_array().map(Vec::as_slice).unwrap_or_default() {
                if signals.len() >= input.max_signals {
                    break;
                }
                let (Some(id), Some(title)) = (task["id"].as_str(), task["title"].as_str()) else { continue };
                let key = format!("{prefix}:{}", hash(id));
                if !seen.insert(key.clone()) {
                    continue;
                }
                let due = task["dueAt"].as_str().map(str::to_owned);
                let dated = match &due {
                    Some(d) => Some(self.day(&cx, d, &input.time_zone).await?),
                    None => None,
                };
                let hints = Hints {
                    due_at: due.clone(),
                    explicit_priority: task["priority"].as_i64(),
                    effort: task["effort"].as_str().map(str::to_owned),
                    ..Hints::default()
                };
                let overdue = prefix == "overdue";
                signals.push(Signal {
                    stable_key: key,
                    source_ref_hash: hash(id),
                    signal_type: match (overdue, due.is_some()) {
                        (true, _) => "overdue_high_priority",
                        (false, true) => "due_soon_high_priority",
                        (false, false) => "at_risk_focus",
                    }
                    .to_owned(),
                    title: title.to_owned(),
                    summary: if overdue {
                        format!("Task overdue{}", dated.map(|d| format!(" since {d}")).unwrap_or_default())
                    } else {
                        format!(
                            "High-priority task needs attention{}",
                            dated.map(|d| format!(" \u{2014} due {d}")).unwrap_or_default()
                        )
                    },
                    occurred_at: overdue.then(|| due.clone().unwrap_or_else(|| input.now.clone())),
                    target_at: if overdue { None } else { due.clone() },
                    expires_at: None,
                    hints,
                });
            }
        }
        let _ = cx.commit().await;
        Ok(ProviderOutput { signals, next_cursor: json!({ "checkedAt": input.now }) })
    }
}
