//! Maps the old app's pg-boss rows to one import record per source job (data rules 120-126).
//!
//! The source queue tables are only read. Records live in `moss_import`, nothing here enqueues
//! work, and a record only becomes runnable when the owner-approved release step hands it to
//! the Rust queue. Reports carry counts, never payloads.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use super::Error;

const SQL: &str = include_str!("../../sql/phase8_pending_jobs.sql");
const CLASSIFICATION: &str = include_str!("../../data/phase8-classification.json");
const DIGEST: &str = "notifications.digest.compose";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Disposition {
    ReadyOnActivation,
    NeedsReconciliation,
    Suppressed,
    VisibleHistory,
}

impl Disposition {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReadyOnActivation => "ready-on-activation",
            Self::NeedsReconciliation => "needs-reconciliation",
            Self::Suppressed => "suppressed",
            Self::VisibleHistory => "visible-history",
        }
    }
}

/// What the classification says about one old queue.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kind {
    pub rust: Option<String>,
    pub idempotent: bool,
}

pub struct Classification {
    queues: BTreeMap<String, Kind>,
    internal_prefixes: Vec<String>,
}

impl Classification {
    pub fn shipped() -> Result<Self, Error> {
        let data: Value = serde_json::from_str(CLASSIFICATION).map_err(|_| Error::Damaged)?;
        let mut queues = BTreeMap::new();
        for (name, entry) in data["queues"].as_object().ok_or(Error::Damaged)? {
            queues.insert(
                name.clone(),
                Kind {
                    rust: entry["rust"]
                        .as_array()
                        .and_then(|list| list.first())
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    idempotent: entry["idempotent"].as_bool().unwrap_or(false),
                },
            );
        }
        let internal_prefixes = data["internalQueuePrefixes"]
            .as_array()
            .ok_or(Error::Damaged)?
            .iter()
            .filter_map(|p| p.as_str().map(str::to_owned))
            .collect();
        Ok(Self {
            queues,
            internal_prefixes,
        })
    }
}

pub struct Facts<'a> {
    pub queue: &'a str,
    pub state: &'a str,
    pub retry_count: i32,
    pub started: bool,
    pub receipt: bool,
    /// pg-boss preserves the old digest handler's sent/skipped/failed result.
    pub digest_result: Option<&'a str>,
    /// A usable saved cursor lies strictly after the old attempt's terminal time.
    pub digest_covered: bool,
    pub actor: bool,
}

/// Total over the old queue's states. An unrecognised state stops the import rather than
/// guessing, because a guess could run work twice or drop it.
pub fn decide(
    class: &Classification,
    facts: &Facts,
) -> Result<(Disposition, &'static str, Option<String>), Error> {
    use Disposition::*;
    if !matches!(
        facts.state,
        "created" | "retry" | "active" | "completed" | "cancelled" | "failed"
    ) {
        return Err(Error::Database("pending work state"));
    }
    // Digest continuity comes from the saved preference, never a replayed send or a second
    // imported schedule. Still classify its outcomes before the unmapped-kind history path:
    // otherwise a new recurring job could repeat the contents of an uncertain source send.
    if facts.queue == DIGEST {
        return Ok(match facts {
            Facts { actor: false, .. } =>
                (VisibleHistory, "no owner account for this digest; kept as history", None),
            Facts { digest_covered: true, .. } =>
                (Suppressed, "later saved watermark covers this old digest attempt; never replayed", None),
            _ if facts.state != "completed" && (facts.started || facts.retry_count > 0 || matches!(facts.state, "active" | "retry" | "failed")) =>
                (NeedsReconciliation, "uncertain digest send; recurring digest held for owner decision", None),
            Facts { receipt: true, digest_result: Some("sent" | "skipped"), .. }
            | Facts { state: "completed", digest_result: Some("sent" | "skipped"), .. } =>
                (Suppressed, "digest already completed; never replayed", None),
            Facts { receipt: true, .. } | Facts { state: "completed", .. } =>
                (NeedsReconciliation, "digest result failed or unknown; recurring digest held for owner decision", None),
            _ => (VisibleHistory, "digest schedule rebuilt from saved preference at server start; old job never replayed", None),
        });
    }
    if class
        .internal_prefixes
        .iter()
        .any(|p| facts.queue.starts_with(p.as_str()))
    {
        return Ok((VisibleHistory, "old queue system job; never executed", None));
    }
    let Some(kind) = class.queues.get(facts.queue) else {
        return Ok((
            VisibleHistory,
            "unknown job kind; kept as history, never executed",
            None,
        ));
    };
    let Some(rust) = kind.rust.clone() else {
        return Ok((
            VisibleHistory,
            "no Rust job kind yet; kept as history, never executed",
            None,
        ));
    };
    let some = Some(rust);
    Ok(match facts.state {
        "completed" if facts.receipt => (
            Suppressed,
            "completed in the old app; completion receipt found",
            some,
        ),
        "completed" => (Suppressed, "completed in the old app", some),
        "cancelled" | "failed" => (
            VisibleHistory,
            "ended in the old app without completing; kept as history",
            some,
        ),
        _ if facts.receipt => (
            Suppressed,
            "completion receipt found; the work already happened",
            some,
        ),
        _ if kind.idempotent && facts.actor => (
            ReadyOnActivation,
            "safe to repeat; runs once after activation",
            some,
        ),
        _ if kind.idempotent => (
            VisibleHistory,
            "no owner account for this job; kept as history",
            None,
        ),
        "created" if facts.retry_count == 0 && !facts.started && facts.actor => (
            ReadyOnActivation,
            "never started in the old app; runs once after activation",
            some,
        ),
        _ => (
            NeedsReconciliation,
            "may have run in the old app and cannot safely repeat; owner decision needed",
            some,
        ),
    })
}

const JOBS: &str = "SELECT j.id::text, j.name, j.state::text, coalesce(j.data::text, 'null'), j.retry_limit, j.retry_count, \
    j.retry_delay, j.retry_backoff, j.start_after::text, j.singleton_key, j.started_on IS NOT NULL, \
    (j.singleton_key IS NOT NULL AND EXISTS (SELECT 1 FROM pgboss.job c WHERE c.name = j.name \
       AND c.singleton_key = j.singleton_key AND c.start_after = j.start_after AND c.data = j.data \
       AND c.state = 'completed' AND c.id <> j.id)), \
    EXISTS (SELECT 1 FROM app.users u WHERE u.id::text = j.data->>'actorUserId'), \
    CASE WHEN j.name <> 'notifications.digest.compose' THEN NULL \
      WHEN j.state = 'completed' THEN j.output->>'status' ELSE receipts.result END, \
    coalesce(CASE WHEN pg_input_is_valid(p.value_json->>'lastDigestSentAt', 'timestamp with time zone') \
      THEN (p.value_json->>'lastDigestSentAt')::timestamptz > \
        CASE WHEN j.state IN ('completed','failed','cancelled') THEN j.completed_on \
          WHEN j.state = 'created' AND j.started_on IS NULL AND j.retry_count = 0 THEN receipts.uncertain_end END \
      ELSE false END, false) \
    FROM pgboss.job j \
    LEFT JOIN LATERAL (SELECT \
      CASE WHEN bool_and(coalesce(c.output->>'status' IN ('sent','skipped'), false)) \
        THEN CASE WHEN bool_or(c.output->>'status' = 'sent') THEN 'sent' ELSE 'skipped' END END AS result, \
      CASE WHEN bool_and(c.completed_on IS NOT NULL OR coalesce(c.output->>'status' IN ('sent','skipped'), false)) \
        THEN max(c.completed_on) FILTER (WHERE coalesce(c.output->>'status' NOT IN ('sent','skipped'), true)) END AS uncertain_end \
      FROM pgboss.job c WHERE j.name = 'notifications.digest.compose' AND j.singleton_key IS NOT NULL AND c.name = j.name \
        AND c.singleton_key = j.singleton_key AND c.start_after = j.start_after AND c.data = j.data \
        AND c.state = 'completed' AND c.id <> j.id) receipts ON true \
    LEFT JOIN app.preferences p ON j.name = 'notifications.digest.compose' \
      AND p.owner_user_id::text = j.data->>'actorUserId' AND p.key = 'notifications:digest' \
    ORDER BY j.id";

const SCHEDULES: &str =
    "SELECT s.name, s.key, s.cron, s.timezone, coalesce(s.data::text, 'null'), \
    EXISTS (SELECT 1 FROM app.users u WHERE u.id::text = s.data->>'actorUserId') \
    FROM pgboss.schedule s ORDER BY s.name, s.key";

/// Only rows that will run keep their payload. Everything else keeps no content at all.
fn stored_params<T: Into<ParamsGate>>(gate: T, data: &str) -> String {
    if gate.into().0 {
        params(data).to_string()
    } else {
        "null".to_string()
    }
}

struct ParamsGate(bool);
impl From<bool> for ParamsGate {
    fn from(b: bool) -> Self {
        Self(b)
    }
}
impl From<Disposition> for ParamsGate {
    fn from(d: Disposition) -> Self {
        Self(d == Disposition::ReadyOnActivation)
    }
}

fn params(data: &str) -> Value {
    let mut value: Value = serde_json::from_str(data).unwrap_or(Value::Null);
    if let Some(object) = value.as_object_mut() {
        object.remove("actorUserId");
    }
    value
}

/// Reads `pgboss.job` and `pgboss.schedule` and records each row once per source installation.
/// Running it again changes nothing and reports the rows it already holds.
pub fn map(client: &mut postgres::Client, installation: &str) -> Result<Value, Error> {
    let class = Classification::shipped()?;
    let fail = |_| Error::Database("pending work");
    client.batch_execute(SQL).map_err(fail)?;
    let mut tx = client.transaction().map_err(fail)?;
    let mut by_disposition: BTreeMap<&str, u64> = BTreeMap::new();
    let mut by_state: BTreeMap<String, u64> = BTreeMap::new();
    let mut reconcile: BTreeMap<String, u64> = BTreeMap::new();
    let (mut total, mut created) = (0u64, 0u64);
    for row in tx.query(JOBS, &[]).map_err(fail)? {
        let id: String = row.get(0);
        let queue: String = row.get(1);
        let state: String = row.get(2);
        let data: String = row.get(3);
        let retry_count: i32 = row.get(5);
        let started: bool = row.get(10);
        let digest_result: Option<String> = row.get(13);
        let facts = Facts {
            queue: &queue,
            state: &state,
            retry_count,
            started,
            receipt: row.get(11),
            digest_result: digest_result.as_deref(),
            digest_covered: row.get(14),
            actor: row.get(12),
        };
        let (disposition, reason, rust) = decide(&class, &facts)?;
        let inserted = tx
            .execute(
                "INSERT INTO moss_import.pending_jobs(source_installation, source_job_id, source_queue, \
                 source_state, disposition, reason, rust_kind, actor_user_id, params, start_after, retry_limit, \
                 retry_count, retry_delay, retry_backoff, singleton_key) \
                 SELECT $1, $2::text::uuid, $3, $4, $5, $6, $7, (CASE WHEN ($8::text::jsonb)->>'actorUserId' ~* '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$' THEN ($8::text::jsonb)->>'actorUserId' END)::uuid, \
                 $9::text::jsonb, $10::text::timestamptz, $11, $12, $13, $14, $15 \
                 ON CONFLICT (source_installation, source_job_id) DO NOTHING",
                &[
                    &installation, &id, &queue, &state, &disposition.as_str(), &reason, &rust, &data,
                    &stored_params(disposition, &data), &row.get::<_, Option<String>>(8),
                    &row.get::<_, Option<i32>>(4), &retry_count, &row.get::<_, Option<i32>>(6),
                    &row.get::<_, Option<bool>>(7), &row.get::<_, Option<String>>(9),
                ],
            )
            .map_err(fail)?;
        created += inserted;
        if inserted > 0
            && queue == DIGEST
            && facts.actor
            && !(disposition == Disposition::Suppressed && facts.digest_result == Some("skipped"))
            && matches!(
                disposition,
                Disposition::NeedsReconciliation | Disposition::Suppressed
            )
        {
            let marker = if disposition == Disposition::Suppressed {
                "notifications:digest-import-receipt"
            } else {
                "notifications:digest-import-hold"
            };
            tx.execute(
                "INSERT INTO app.preferences(owner_user_id, key, value_json) \
                 SELECT actor_user_id, $3, 'true'::jsonb \
                 FROM moss_import.pending_jobs WHERE source_installation=$1 AND source_job_id=$2::text::uuid \
                 ON CONFLICT (owner_user_id, key) DO NOTHING",
                &[&installation, &id, &marker],
            ).map_err(fail)?;
        }
        total += 1;
        *by_disposition.entry(disposition.as_str()).or_default() += 1;
        *by_state.entry(state).or_default() += 1;
        if disposition == Disposition::NeedsReconciliation {
            *reconcile.entry(queue).or_default() += 1;
        }
    }
    let (mut sched_total, mut sched_created) = (0u64, 0u64);
    let mut sched_by: BTreeMap<&str, u64> = BTreeMap::new();
    for row in tx.query(SCHEDULES, &[]).map_err(fail)? {
        let name: String = row.get(0);
        let data: String = row.get(4);
        let actor: bool = row.get(5);
        let kind = class.queues.get(&name).and_then(|k| k.rust.clone());
        let (disposition, reason) = match (&kind, actor) {
            _ if name == DIGEST => (
                "visible-history",
                "digest schedule rebuilt from saved preference at server start; old schedule never released",
            ),
            (Some(_), true) => (
                "ready-on-activation",
                "recurring schedule; recreated after activation",
            ),
            (Some(_), false) => (
                "visible-history",
                "no owner account for this schedule; kept as history",
            ),
            (None, _) => (
                "visible-history",
                "no Rust job kind; kept as history, never scheduled",
            ),
        };
        let key: String = row.get(1);
        let inserted = tx
            .execute(
                "INSERT INTO moss_import.schedules(source_installation, source_name, source_key, cron, \
                 timezone, disposition, reason, rust_kind, actor_user_id, params) \
                 SELECT $1, $2, $3, $4, $5, $6, $7, $8, (CASE WHEN ($9::text::jsonb)->>'actorUserId' ~* '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$' THEN ($9::text::jsonb)->>'actorUserId' END)::uuid, $10::text::jsonb \
                 ON CONFLICT (source_installation, source_name, source_key) DO NOTHING",
                &[
                    &installation, &name, &key, &row.get::<_, String>(2), &row.get::<_, Option<String>>(3),
                    &disposition, &reason, &kind, &data, &stored_params(disposition == "ready-on-activation", &data),
                ],
            )
            .map_err(fail)?;
        sched_created += inserted;
        sched_total += 1;
        *sched_by.entry(disposition).or_default() += 1;
    }
    tx.commit().map_err(fail)?;
    Ok(json!({
        "sourceInstallation": installation,
        "jobs": {"total": total, "newRecords": created, "alreadyRecorded": total - created,
                 "byDisposition": by_disposition, "bySourceState": by_state},
        "needsReconciliation": reconcile.iter().map(|(q, n)| json!({"queue": q, "jobs": n})).collect::<Vec<_>>(),
        "schedules": {"total": sched_total, "newRecords": sched_created, "byDisposition": sched_by},
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts<'a>(queue: &'a str, state: &'a str) -> Facts<'a> {
        Facts {
            queue,
            state,
            retry_count: 0,
            started: false,
            receipt: false,
            digest_result: None,
            digest_covered: false,
            actor: true,
        }
    }

    fn disposition(f: &Facts) -> Disposition {
        decide(&Classification::shipped().unwrap(), f).unwrap().0
    }

    #[test]
    fn digest_history_never_replays_and_uncertain_mail_needs_reconciliation() {
        for state in ["active", "retry", "failed"] {
            assert_eq!(
                disposition(&facts("notifications.digest.compose", state)),
                Disposition::NeedsReconciliation
            );
        }
        let mut started = facts("notifications.digest.compose", "created");
        started.started = true;
        assert_eq!(disposition(&started), Disposition::NeedsReconciliation);
        let mut retried = facts("notifications.digest.compose", "created");
        retried.retry_count = 1;
        assert_eq!(disposition(&retried), Disposition::NeedsReconciliation);
        for result in [Some("failed"), None, Some("unknown")] {
            let mut completed = facts(DIGEST, "completed");
            completed.digest_result = result;
            assert_eq!(disposition(&completed), Disposition::NeedsReconciliation);
        }
        for result in ["sent", "skipped"] {
            let mut completed = facts(DIGEST, "completed");
            completed.digest_result = Some(result);
            assert_eq!(disposition(&completed), Disposition::Suppressed);
        }
        let mut receipt = facts("notifications.digest.compose", "created");
        receipt.receipt = true;
        receipt.digest_result = Some("sent");
        assert_eq!(disposition(&receipt), Disposition::Suppressed);
        receipt.digest_result = Some("failed");
        assert_eq!(disposition(&receipt), Disposition::NeedsReconciliation);
        let mut covered = facts(DIGEST, "completed");
        covered.digest_covered = true;
        assert_eq!(disposition(&covered), Disposition::Suppressed);
        covered.state = "created";
        covered.receipt = true;
        covered.digest_result = Some("failed");
        assert_eq!(disposition(&covered), Disposition::Suppressed);
        for state in ["created", "cancelled"] {
            assert_eq!(
                disposition(&facts("notifications.digest.compose", state)),
                Disposition::VisibleHistory
            );
        }
    }

    #[test]
    fn idempotent_pending_work_is_ready() {
        assert_eq!(
            disposition(&facts("notes.sync", "created")),
            Disposition::ReadyOnActivation
        );
    }

    #[test]
    fn started_or_retried_non_idempotent_work_needs_reconciliation() {
        let mut active = facts("finance.sync-run", "active");
        active.started = true;
        active.retry_count = 1;
        assert_eq!(disposition(&active), Disposition::NeedsReconciliation);
        let mut retry = facts("finance.sync-run", "retry");
        retry.retry_count = 1;
        assert_eq!(disposition(&retry), Disposition::NeedsReconciliation);
    }

    #[test]
    fn a_receipt_suppresses_pending_work() {
        let mut f = facts("news.refresh", "created");
        f.receipt = true;
        assert_eq!(disposition(&f), Disposition::Suppressed);
    }

    #[test]
    fn unknown_queue_is_history() {
        assert_eq!(
            disposition(&facts("planted.unknown-queue", "created")),
            Disposition::VisibleHistory
        );
    }

    #[test]
    fn unknown_state_stops_the_import() {
        assert!(decide(
            &Classification::shipped().unwrap(),
            &facts("notes.sync", "mystery")
        )
        .is_err());
    }
}
