//! `proactive-scan-source`: reads one source for one owner and turns the signals worth showing
//! into cards on Today.
//!
//! Ported from `packages/proactive-monitoring/src/scanner.ts` and `jobs.ts`. A source supplies
//! signals through a [`SignalProvider`]. The scan ranks them with the priority scorer, places the
//! best ones through the card placement rules, and advances the source's cursor.
//!
//! The payload carries the owner, the source and the reason only.

use std::{collections::HashMap, sync::Arc};

use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};
use moss_module_host::{
    proactive_cards::{self, Candidate as Card, Placement},
    quiet_hours,
};
use moss_platform_contracts::{Actor, Error};
use moss_platform_jobs::Queue;
use serde_json::{json, Value};
use usefulness_rules::{priority, proactive as rules};
use uuid::Uuid;

use crate::chat_jobs::db;
use crate::HostJobs;

pub const PROACTIVE_SCAN: &str = "proactive.scan-source";
pub const SCAN_CRON: &str = "*/30 * * * *";
pub const SCAN_SOURCES: [&str; 4] = ["tasks", "calendar", "email", "notes"];
pub const SCAN_REASONS: [&str; 3] = ["source-sync", "manual-refresh", "scheduled-check"];

/// Most signals one source returns per scan.
pub const MAX_SIGNALS: usize = 20;

/// Failure classes that mean a source's module is absent or not answering. They do not start the
/// 15-minute cooldown.
pub const ABSENT_MODULE_CLASSES: [&str; 5] = [
    "ModulesUnavailable",
    "TasksCallFailed",
    "CalendarCallFailed",
    "NotesCallFailed",
    "EmailCallFailed",
];

/// What a provider is asked for.
pub struct ProviderInput {
    pub owner: Uuid,
    /// The cursor the last good scan saved. An empty object on the first scan.
    pub since_cursor: Value,
    /// The scan time, RFC 3339.
    pub now: String,
    /// The owner's time zone name.
    pub time_zone: String,
    /// The owner's region tag, for example "en-US", which sets how dates read.
    pub region: String,
    /// True when the owner reads a 12-hour clock. The default is the 24-hour clock.
    pub hour12: bool,
    /// The owner's enabled priority anchors, which the notes source matches against.
    pub anchors: Vec<AnchorTerm>,
    pub max_signals: usize,
}

/// An anchor label with its aliases.
#[derive(Clone, Debug, PartialEq)]
pub struct AnchorTerm {
    pub label: String,
    pub aliases: Vec<String>,
}

/// The dates and weights the scorer reads from a candidate.
#[derive(Clone, Debug, Default)]
pub struct Hints {
    pub due_at: Option<String>,
    pub starts_at: Option<String>,
    pub do_at: Option<String>,
    pub explicit_priority: Option<i64>,
    pub effort: Option<String>,
}

/// One thing a source noticed.
#[derive(Clone, Debug)]
pub struct Signal {
    pub stable_key: String,
    pub source_ref_hash: String,
    pub signal_type: String,
    pub title: String,
    pub summary: String,
    pub occurred_at: Option<String>,
    pub target_at: Option<String>,
    pub expires_at: Option<String>,
    pub hints: Hints,
}

pub struct ProviderOutput {
    pub signals: Vec<Signal>,
    pub next_cursor: Value,
}

/// A source's scanner. The error text names the class of failure and carries no private data.
#[async_trait]
pub trait SignalProvider: Send + Sync {
    async fn collect(&self, input: &ProviderInput) -> Result<ProviderOutput, String>;
}

/// The providers a scan can use, by source name.
pub type Providers = HashMap<String, Arc<dyn SignalProvider>>;

/// What one scan did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ScanResult {
    pub skipped: Option<&'static str>,
    pub signals_received: usize,
    pub cards_placed: usize,
    pub cards_deferred: usize,
    pub cards_suppressed: usize,
}

fn skipped(reason: &'static str) -> ScanResult {
    ScanResult {
        skipped: Some(reason),
        ..ScanResult::default()
    }
}

/// Queues one scan. The same idempotency text always names the same job, so a repeat is dropped.
pub async fn enqueue_scan(
    queue: &Queue,
    owner: Uuid,
    source: &str,
    reason: &str,
    idempotency: &str,
) -> Result<(), Error> {
    queue
        .enqueue(
            Actor::from_authenticated_session(owner, Uuid::new_v4()),
            PROACTIVE_SCAN,
            crate::payload_with(
                owner,
                PROACTIVE_SCAN,
                json!({ "source": source, "reason": reason }),
            ),
            Uuid::new_v5(&owner, idempotency.as_bytes()),
            Utc::now(),
        )
        .await
        .map(|_| ())
}

fn schedule_id(owner: Uuid, source: &str) -> Uuid {
    Uuid::new_v5(&owner, format!("{PROACTIVE_SCAN}/{source}").as_bytes())
}

/// Saves the 30-minute schedule for every source that is on, and removes it for the others.
/// Safe to repeat. A schedule that already exists keeps its saved next run.
pub async fn reconcile_schedules(
    queue: &Queue,
    owner: Uuid,
    enabled: &(dyn Fn(&str) -> bool + Sync),
    providers: &[&str],
) -> Result<(), Error> {
    for source in SCAN_SOURCES.iter().filter(|s| providers.contains(s)) {
        let actor = Actor::from_authenticated_session(owner, Uuid::new_v4());
        let id = schedule_id(owner, source);
        if enabled(source) {
            queue
                .ensure_schedule(
                    actor,
                    id,
                    PROACTIVE_SCAN,
                    crate::payload_with(
                        owner,
                        PROACTIVE_SCAN,
                        json!({ "source": source, "reason": "scheduled-check" }),
                    ),
                    SCAN_CRON,
                    "UTC",
                    Utc::now(),
                )
                .await?;
        } else {
            queue.unschedule(actor, id).await?;
        }
    }
    Ok(())
}

/// Local days from today to a date, in the owner's zone. Dates without a time count as that day.
async fn day_diff(
    cx: &safety_core::db::DataContext,
    value: &Option<String>,
    zone: &str,
    now: &str,
) -> Result<Option<i64>, Error> {
    let Some(value) = value else { return Ok(None) };
    let row = cx
        .db()
        .query_one(
            "SELECT (CASE WHEN $1::text ~ '^\\d{4}-\\d{2}-\\d{2}$' THEN $1::text::date
                          ELSE ($1::text::timestamptz AT TIME ZONE $2)::date END
                     - ($3::text::timestamptz AT TIME ZONE $2)::date)::bigint",
            &[value, &zone, &now],
        )
        .await
        .map_err(db)?;
    Ok(Some(row.get(0)))
}

fn millis(value: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(value)
        .map(|t| t.timestamp_millis())
        .ok()
        .or_else(|| {
            NaiveDate::parse_from_str(value, "%Y-%m-%d")
                .ok()
                .and_then(|d| d.and_hms_opt(0, 0, 0))
                .map(|t| t.and_utc().timestamp_millis())
        })
}

/// Saves the cursor and the check time after a good scan, and clears any recorded failure.
async fn advance(
    cx: &safety_core::db::DataContext,
    owner: Uuid,
    source: &str,
    cursor: Value,
) -> Result<(), Error> {
    cx.db()
        .execute(
            "INSERT INTO app.proactive_monitor_state
               (owner_user_id, source, cursor_json, last_checked_at, failure_count, updated_at)
             VALUES ($1, $2, $3, now(), 0, now())
             ON CONFLICT (owner_user_id, source) DO UPDATE
               SET cursor_json = EXCLUDED.cursor_json, last_checked_at = now(),
                   failure_count = 0, last_error_class = NULL, updated_at = now()",
            &[&owner, &source, &cursor],
        )
        .await
        .map(|_| ())
        .map_err(db)
}

/// Runs one scan as the owner. Commits on return.
pub async fn scan(
    jobs: &HostJobs,
    owner: Uuid,
    source: &str,
    reason: &str,
    provider: &dyn SignalProvider,
    now: DateTime<Utc>,
) -> Result<ScanResult, Error> {
    let cx = jobs.open_cx(owner).await?;
    let now_text = now.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);

    let saved = proactive_cards::saved_preference(&cx, owner)
        .await
        .map_err(db)?;
    if !rules::source_enabled(&saved, source) {
        cx.commit().await.map_err(db)?;
        let pref = rules::effective(&saved);
        let why = if source != "email" && pref["enabled"] != json!(true) {
            "monitoring_disabled"
        } else {
            "source_disabled"
        };
        return Ok(skipped(why));
    }

    if reason != "source-sync" {
        let age = cx
            .db()
            .query_opt(
                "SELECT (EXTRACT(EPOCH FROM (now() - last_checked_at)) * 1000)::bigint
                   FROM app.proactive_monitor_state
                  WHERE owner_user_id=$1 AND source=$2 AND last_checked_at IS NOT NULL",
                &[&owner, &source],
            )
            .await
            .map_err(db)?
            .map(|r| r.get::<_, i64>(0));
        if age.is_some_and(|ms| ms < rules::REFRESH_COOLDOWN_MS) {
            cx.commit().await.map_err(db)?;
            return Ok(skipped("cooldown"));
        }
    }

    let owner_saved = quiet_hours::saved(&cx, owner).await.map_err(db)?;
    let (zone, region) = (owner_saved.owner_zone(), owner_saved.owner_region());
    let stored_model: Option<Value> = cx
        .db()
        .query_opt(
            "SELECT value_json FROM app.preferences WHERE owner_user_id=$1 AND key='priority.model.v1'",
            &[&owner],
        )
        .await
        .map_err(db)?
        .map(|r| r.get(0));
    let model = priority::parse_model(stored_model.as_ref());
    let since_cursor: Value = cx
        .db()
        .query_opt(
            "SELECT cursor_json FROM app.proactive_monitor_state WHERE owner_user_id=$1 AND source=$2",
            &[&owner, &source],
        )
        .await
        .map_err(db)?
        .map(|r| r.get(0))
        .unwrap_or_else(|| json!({}));

    let input = ProviderInput {
        owner,
        since_cursor,
        now: now_text.clone(),
        time_zone: zone.clone(),
        region,
        hour12: owner_saved.owner_hour12(),
        anchors: model
            .anchors
            .iter()
            .filter(|a| a.enabled)
            .map(|a| AnchorTerm {
                label: a.label.clone(),
                aliases: a.aliases.clone(),
            })
            .collect(),
        max_signals: MAX_SIGNALS,
    };
    // The provider may call other modules, so no database connection stays open across it.
    cx.commit().await.map_err(db)?;
    let collected = provider.collect(&input).await;
    let cx = jobs.open_cx(owner).await?;
    let output = match collected {
        Ok(output) => output,
        Err(class) => {
            // A source whose module is absent must not start the 15-minute cooldown, or the first
            // refresh after the module is installed would be skipped.
            let cools = !ABSENT_MODULE_CLASSES.contains(&class.as_str());
            cx.db()
                .execute(
                    "INSERT INTO app.proactive_monitor_state
                       (owner_user_id, source, last_checked_at, failure_count, last_error_class, updated_at)
                     VALUES ($1, $2, CASE WHEN $4 THEN now() END, 1, $3, now())
                     ON CONFLICT (owner_user_id, source) DO UPDATE
                       SET last_checked_at = CASE WHEN $4 THEN now()
                                                  ELSE app.proactive_monitor_state.last_checked_at END,
                           failure_count = app.proactive_monitor_state.failure_count + 1,
                           last_error_class = $3, updated_at = now()",
                    &[&owner, &source, &class, &cools],
                )
                .await
                .map_err(db)?;
            cx.commit().await.map_err(db)?;
            return Ok(skipped("provider_error"));
        }
    };

    let allowed: Vec<&Signal> = output
        .signals
        .iter()
        .filter(|s| priority::allowed_signal(source, &s.signal_type))
        .collect();
    let mut candidates = Vec::with_capacity(allowed.len());
    for (index, s) in allowed.iter().enumerate() {
        let h = &s.hints;
        let time = [&h.due_at, &h.starts_at, &h.do_at, &s.occurred_at]
            .into_iter()
            .flatten()
            .next();
        candidates.push(priority::Candidate {
            source: source.to_owned(),
            title: s.title.clone(),
            due_diff: day_diff(&cx, &h.due_at, &zone, &now_text).await?,
            starts_diff: day_diff(&cx, &h.starts_at, &zone, &now_text).await?,
            do_diff: day_diff(&cx, &h.do_at, &zone, &now_text).await?,
            time_ms: time.and_then(|t| millis(t)),
            effort: h.effort.clone(),
            explicit_priority: h.explicit_priority,
            signal_type: Some(priority::map_signal(&s.signal_type).to_owned()),
            text_for_anchor_match: vec![s.title.clone(), s.summary.clone()],
            key: index,
        });
    }

    let Some(ranked) = priority::rank_with(&model, &candidates, 1.0, &crate::locale::title_order())
    else {
        advance(&cx, owner, source, output.next_cursor).await?;
        cx.commit().await.map_err(db)?;
        return Ok(skipped("scorer_error"));
    };

    let mut result = ScanResult {
        signals_received: output.signals.len(),
        ..ScanResult::default()
    };
    for r in ranked
        .iter()
        .filter(|r| r.band == "critical" || r.band == "high")
    {
        let Some(s) = allowed.get(r.key) else {
            continue;
        };
        let card = Card {
            source: source.to_owned(),
            stable_key: s.stable_key.clone(),
            source_ref_hash: s.source_ref_hash.clone(),
            title: s.title.clone(),
            summary: s.summary.clone(),
            signal_type: s.signal_type.clone(),
            priority_band: r.band.to_owned(),
            priority_reasons: json!(r.reasons),
            occurred_at: s.occurred_at.clone(),
            target_at: s.target_at.clone(),
            expires_at: s.expires_at.clone(),
            metadata: json!({ "providerVersion": 1 }),
        };
        match proactive_cards::place(&cx, &card, &now_text)
            .await
            .map_err(db)?
        {
            Placement::Refused(_) => result.cards_suppressed += 1,
            Placement::Placed { deferred: true, .. } => result.cards_deferred += 1,
            Placement::Placed { .. } => result.cards_placed += 1,
        }
    }
    advance(&cx, owner, source, output.next_cursor).await?;
    cx.commit().await.map_err(db)?;
    // Counts only. The parity proof reads this line to see that a source found its planted item.
    safety_core::http::log(json!({
        "level": "info", "msg": "proactive scan", "source": source,
        "signalsReceived": result.signals_received, "cardsPlaced": result.cards_placed,
        "cardsDeferred": result.cards_deferred, "cardsSuppressed": result.cards_suppressed,
    }));
    Ok(result)
}

impl HostJobs {
    pub(crate) async fn proactive_scan(&self, owner: Uuid, params: &Value) -> Result<(), Error> {
        let source = params["source"].as_str().ok_or(Error::InvalidPayload)?;
        let reason = params["reason"].as_str().ok_or(Error::InvalidPayload)?;
        let Some(provider) = self.proactive.get(source) else {
            return Ok(());
        };
        scan(self, owner, source, reason, provider.as_ref(), Utc::now())
            .await
            .map(|_| ())
    }
}
