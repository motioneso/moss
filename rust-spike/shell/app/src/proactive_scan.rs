//! The proactive scan inside the app: the Tasks reader, the refresh queue sink and the
//! schedule reconcile.
//!
//! The Tasks reader reaches tasks only through the Tasks module's public `listDriftTasks` call.
//! It never reads the tasks tables.

use std::sync::{Arc, OnceLock};

use async_trait::async_trait;
use moss_host_jobs::proactive_scan::{
    Hints, ProviderInput, ProviderOutput, Signal, SignalProvider,
};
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

/// Sources this server can scan.
pub const REGISTERED: [&str; 4] = ["tasks", "calendar", "email", "notes"];

/// Sends a refresh's scans to the real job queue once the app has started it.
pub struct QueueSink(pub &'static OnceLock<Arc<Queue>>);

#[async_trait]
impl ScanSink for QueueSink {
    async fn enqueue(
        &self,
        actor: Uuid,
        source: &str,
        reason: &str,
        key: &str,
    ) -> Result<bool, String> {
        let Some(queue) = self.0.get() else {
            return Ok(false);
        };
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
        if proactive_cards::source_on(&cx, source)
            .await
            .unwrap_or(false)
        {
            on.push(source);
        }
    }
    if cx.commit().await.is_err() {
        eprintln!("moss-server: proactive schedule not saved: settings read failed");
        return;
    }
    if let Err(error) = moss_host_jobs::proactive_scan::reconcile_schedules(
        queue,
        actor,
        &|s| on.contains(&s),
        &REGISTERED,
    )
    .await
    {
        eprintln!("moss-server: proactive schedule not saved: {error:?}");
    }
}

fn hash(id: &str) -> String {
    format!("{:x}", Sha256::digest(id.as_bytes()))[..16].to_owned()
}

pub struct TasksSignals {
    pub modules: Slot,
}

/// Turns the Tasks module's drift reply into signals: overdue tasks first, then at-risk ones, at
/// most `max_signals`, one per task per list.
pub fn signals_from(reply: &Value, input: &ProviderInput) -> Vec<Signal> {
    let mut signals: Vec<Signal> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (list, prefix) in [("overdue", "overdue"), ("atRisk", "at-risk")] {
        for task in reply[list]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
        {
            if signals.len() >= input.max_signals {
                break;
            }
            let (Some(id), Some(title)) = (task["id"].as_str(), task["title"].as_str()) else {
                continue;
            };
            let key = format!("{prefix}:{}", hash(id));
            if !seen.insert(key.clone()) {
                continue;
            }
            let due = task["dueAt"].as_str().map(str::to_owned);
            let dated = due
                .as_deref()
                .map(|d| moss_host_jobs::locale::format_date(d, &input.time_zone, &input.region));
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
                    format!(
                        "Task overdue{}",
                        dated.map(|d| format!(" since {d}")).unwrap_or_default()
                    )
                } else {
                    format!(
                        "High-priority task needs attention{}",
                        dated
                            .map(|d| format!(" \u{2014} due {d}"))
                            .unwrap_or_default()
                    )
                },
                occurred_at: overdue.then(|| due.clone().unwrap_or_else(|| input.now.clone())),
                target_at: if overdue { None } else { due.clone() },
                expires_at: None,
                hints,
            });
        }
    }
    signals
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
            application.installer.call(
                "tasks",
                access,
                "api",
                r#"{"name":"listDriftTasks","parameters":{}}"#,
            )
        })
        .await
        .map_err(|_| "JoinError")?
        .map_err(|_| "TasksCallFailed")?;
        let reply: Value = serde_json::from_str(&reply).map_err(|_| "TasksReplyInvalid")?;
        Ok(ProviderOutput {
            signals: signals_from(&reply, input),
            next_cursor: json!({ "checkedAt": input.now }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(max_signals: usize, region: &str) -> ProviderInput {
        ProviderInput {
            owner: Uuid::nil(),
            since_cursor: json!({}),
            now: "2026-12-07T12:00:00.000Z".into(),
            time_zone: "America/Los_Angeles".into(),
            region: region.into(),
            hour12: false,
            anchors: Vec::new(),
            max_signals,
        }
    }

    fn task(id: &str, due: Option<&str>) -> Value {
        json!({ "id": id, "title": format!("Task {id}"), "dueAt": due, "priority": 5 })
    }

    #[test]
    fn overdue_and_at_risk_get_their_own_signal_types_and_wording() {
        let reply = json!({
            "overdue": [task("a", Some("2026-12-01T20:00:00Z")), task("b", None)],
            "atRisk": [task("c", Some("2026-12-09T20:00:00Z")), task("d", None)]
        });
        let s = signals_from(&reply, &input(20, "en-US"));
        let kinds: Vec<_> = s.iter().map(|x| x.signal_type.as_str()).collect();
        assert_eq!(
            kinds,
            [
                "overdue_high_priority",
                "overdue_high_priority",
                "due_soon_high_priority",
                "at_risk_focus"
            ]
        );
        assert_eq!(s[0].summary, "Task overdue since Dec 1, 2026");
        assert_eq!(s[1].summary, "Task overdue");
        assert_eq!(
            s[2].summary,
            "High-priority task needs attention \u{2014} due Dec 9, 2026"
        );
        assert_eq!(s[3].summary, "High-priority task needs attention");
        assert_eq!(
            s[1].occurred_at.as_deref(),
            Some("2026-12-07T12:00:00.000Z")
        );
    }

    #[test]
    fn dates_follow_the_owners_region() {
        let reply = json!({ "overdue": [task("a", Some("2026-12-01T20:00:00Z"))], "atRisk": [] });
        let s = signals_from(&reply, &input(20, "en-GB"));
        assert_eq!(s[0].summary, "Task overdue since 1 Dec 2026");
    }

    #[test]
    fn a_task_in_both_lists_gets_two_signals_with_different_keys() {
        let reply = json!({ "overdue": [task("a", None)], "atRisk": [task("a", None)] });
        let s = signals_from(&reply, &input(20, "en-US"));
        assert_eq!(s.len(), 2);
        assert_ne!(s[0].stable_key, s[1].stable_key);
    }

    #[test]
    fn a_repeated_task_in_one_list_counts_once() {
        let reply = json!({ "overdue": [task("a", None), task("a", None)], "atRisk": [] });
        assert_eq!(signals_from(&reply, &input(20, "en-US")).len(), 1);
    }

    #[test]
    fn no_more_than_the_cap_comes_back() {
        let many: Vec<Value> = (0..30).map(|i| task(&format!("t{i}"), None)).collect();
        let reply = json!({ "overdue": many, "atRisk": [task("late", None)] });
        assert_eq!(signals_from(&reply, &input(20, "en-US")).len(), 20);
    }

    #[test]
    fn the_signal_carries_a_hash_of_the_id_not_the_id() {
        let reply = json!({ "overdue": [task("secret-task-id", None)], "atRisk": [] });
        let s = signals_from(&reply, &input(20, "en-US"));
        assert!(!s[0].stable_key.contains("secret-task-id"));
        assert_eq!(s[0].source_ref_hash.len(), 16);
    }

    #[test]
    fn tasks_without_an_id_or_title_are_skipped() {
        let reply = json!({ "overdue": [{ "title": "no id" }, { "id": "x" }], "atRisk": [] });
        assert!(signals_from(&reply, &input(20, "en-US")).is_empty());
    }

    #[tokio::test]
    async fn the_sink_reports_not_queued_when_no_queue_is_running() {
        static EMPTY: OnceLock<Arc<Queue>> = OnceLock::new();
        let sink = QueueSink(&EMPTY);
        assert_eq!(
            sink.enqueue(Uuid::nil(), "tasks", "manual-refresh", "k")
                .await,
            Ok(false)
        );
    }
}
