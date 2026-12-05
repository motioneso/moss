//! Hands the old app's imported work to the Rust queue after the owner approves activation.
//!
//! The importer writes `moss_import.pending_jobs` and `moss_import.schedules`; only rows marked
//! ready are released. Each release uses the source job ID as the queue idempotency key, so a
//! repeated release adds nothing. A row the resolver cannot map stays unreleased and visible.
use crate::Queue;
use chrono::{DateTime, Utc};
use moss_platform_contracts::{Actor, Error};
use serde_json::Value;
use tokio_postgres::Client;
use uuid::Uuid;

pub struct Ready {
    pub source_job_id: Uuid,
    pub source_queue: String,
    pub rust_kind: String,
    pub actor_user_id: Uuid,
    pub params: Value,
    pub start_after: Option<DateTime<Utc>>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Released {
    pub enqueued: u64,
    pub already_released: u64,
    pub unresolved: u64,
    pub schedules: u64,
}

fn database(_: tokio_postgres::Error) -> Error {
    Error::Database
}

/// `admin` is the importer's own connection (it alone reads `moss_import`). `queue` is the
/// producer queue handle. `resolve` returns the Rust queue name and metadata envelope for one
/// imported row, or `None` when that module is not installed or qualified.
pub async fn release_ready(
    admin: &Client,
    queue: &Queue,
    resolve: &dyn Fn(&Ready) -> Option<(String, Value)>,
    now: DateTime<Utc>,
) -> Result<Released, Error> {
    let mut out = Released::default();
    let rows = admin
        .query(
            "SELECT source_job_id, source_queue, rust_kind, actor_user_id, coalesce(params, 'null'::jsonb), start_after \
             FROM moss_import.pending_jobs WHERE disposition = 'ready-on-activation' AND released_job_id IS NULL \
             AND actor_user_id IS NOT NULL ORDER BY source_installation, source_job_id",
            &[],
        )
        .await
        .map_err(database)?;
    for row in rows {
        let ready = Ready {
            source_job_id: row.get(0),
            source_queue: row.get(1),
            rust_kind: row.get(2),
            actor_user_id: row.get(3),
            params: row.get(4),
            start_after: row.get(5),
        };
        let Some((name, payload)) = resolve(&ready) else {
            out.unresolved += 1;
            continue;
        };
        let actor = Actor::from_authenticated_session(ready.actor_user_id, Uuid::new_v4());
        let at = ready.start_after.map_or(now, |t| t.max(now));
        let fresh = queue
            .enqueue(actor, &name, payload, ready.source_job_id, at)
            .await?;
        if fresh.is_some() {
            out.enqueued += 1;
        } else {
            out.already_released += 1;
        }
        admin
            .execute(
                "UPDATE moss_import.pending_jobs p SET released_job_id = j.id FROM moss_queue.jobs j \
                 WHERE p.source_job_id = $1 AND j.actor_user_id = p.actor_user_id AND j.queue = $2 \
                 AND j.idempotency_key = p.source_job_id",
                &[&ready.source_job_id, &name],
            )
            .await
            .map_err(database)?;
    }
    let schedules = admin
        .query(
            "SELECT source_installation, source_name, source_key, cron, timezone, rust_kind, actor_user_id, \
             coalesce(params, 'null'::jsonb) FROM moss_import.schedules \
             WHERE disposition = 'ready-on-activation' AND NOT released AND actor_user_id IS NOT NULL",
            &[],
        )
        .await
        .map_err(database)?;
    for row in schedules {
        let (installation, name, key): (String, String, String) =
            (row.get(0), row.get(1), row.get(2));
        let (cron, timezone): (String, Option<String>) = (row.get(3), row.get(4));
        let ready = Ready {
            source_job_id: Uuid::nil(),
            source_queue: name.clone(),
            rust_kind: row.get(5),
            actor_user_id: row.get(6),
            params: row.get(7),
            start_after: None,
        };
        let Some((queue_name, payload)) = resolve(&ready) else {
            out.unresolved += 1;
            continue;
        };
        let id = Uuid::new_v5(
            &Uuid::NAMESPACE_OID,
            format!("{installation}|{name}|{key}").as_bytes(),
        );
        let actor = Actor::from_authenticated_session(ready.actor_user_id, Uuid::new_v4());
        queue
            .schedule(
                actor,
                id,
                &queue_name,
                payload,
                &cron,
                timezone.as_deref().unwrap_or("UTC"),
                now,
            )
            .await?;
        admin
            .execute(
                "UPDATE moss_import.schedules SET released = true WHERE source_installation = $1 \
                 AND source_name = $2 AND source_key = $3",
                &[&installation, &name, &key],
            )
            .await
            .map_err(database)?;
        out.schedules += 1;
    }
    Ok(out)
}
