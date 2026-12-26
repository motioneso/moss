//! Durable metadata queue. Connection handles stay private to this crate.
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use moss_platform_contracts::{Actor, Error, Metadata, QueueSpec};
use serde_json::Value;
use std::{collections::BTreeMap, str::FromStr};
use tokio::sync::Mutex;
use tokio_postgres::{Client, Config, NoTls, Transaction};
use uuid::Uuid;

pub mod import;
/// Adds finished-job retention to a queue table made before it existed. Run it only on a table
/// without the retention column, and always follow it with `CANCELLED_MIGRATION`.
pub const RETENTION_MIGRATION: &str = include_str!("../sql/0002_retention.sql");
/// Adds the cancelled state to a queue table that lacks it. Safe to repeat.
pub const CANCELLED_MIGRATION: &str = include_str!("../sql/0003_cancelled.sql");
/// Adds expiry of never-started rows to a queue table that lacks it. Safe to repeat.
pub const EXPIRY_MIGRATION: &str = include_str!("../sql/0004_expiry.sql");
/// The whole queue schema for a fresh database.
pub const MIGRATION: &str = concat!(
    include_str!("../sql/0001_queue.sql"),
    "\n",
    include_str!("../sql/0002_retention.sql"),
    "\n",
    include_str!("../sql/0003_cancelled.sql"),
    "\n",
    include_str!("../sql/0004_expiry.sql")
);
/// Rows deleted per statement, so a large backlog never holds the table for long.
const PURGE_BATCH: i64 = 500;
/// Batches one sweep may run before it yields to the next pass.
const PURGE_BATCHES_PER_SWEEP: u32 = 20;
/// Least time between sweeps on one queue handle.
const SWEEP_EVERY: std::time::Duration = std::time::Duration::from_secs(60);
/// Longest wait for a new connection and its role check.
const CONNECT_LIMIT: std::time::Duration = std::time::Duration::from_secs(10);
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Producer,
    Worker,
}
pub struct Queue {
    config: Config,
    client: Mutex<Option<Client>>,
    specs: BTreeMap<String, QueueSpec>,
    role: Role,
    last_sweep: std::sync::Mutex<Option<std::time::Instant>>,
}
pub struct ClaimedJob {
    pub id: Uuid,
    pub actor: Actor,
    pub metadata: Metadata,
    token: Uuid,
    lease_seconds: u32,
}
/// The safety core implements this by opening a DataContext for this actor and request id.
/// Handlers re-read content through that context. Errors carry only a fixed code.
#[async_trait]
pub trait JobHandler: Send + Sync {
    async fn execute_in_data_context(&self, actor: Actor, metadata: &Metadata)
        -> Result<(), Error>;
}
fn database(_: tokio_postgres::Error) -> Error {
    Error::Database
}
enum TxError {
    Db(tokio_postgres::Error),
    App(Error),
}
impl From<tokio_postgres::Error> for TxError {
    fn from(err: tokio_postgres::Error) -> Self {
        Self::Db(err)
    }
}
impl From<Error> for TxError {
    fn from(err: Error) -> Self {
        Self::App(err)
    }
}
fn is_connection_error(error: &tokio_postgres::Error) -> bool {
    if error.is_closed() {
        return true;
    }
    if let Some(db) = error.as_db_error() {
        let code = db.code().code();
        return code.starts_with("08") || matches!(code, "57P01" | "57P02" | "57P03");
    }
    let mut source = std::error::Error::source(error);
    while let Some(err) = source {
        if err.is::<std::io::Error>() {
            return true;
        }
        source = err.source();
    }
    false
}
/// Opens a connection and checks its role. The queue lock is held meanwhile, so a database that
/// takes the connection but never answers must not hold it for ever.
async fn open_client(config: &Config, role: Role) -> Result<Client, Error> {
    tokio::time::timeout(CONNECT_LIMIT, connect_as(config, role))
        .await
        .map_err(|_| Error::Database)?
}
async fn connect_as(config: &Config, role: Role) -> Result<Client, Error> {
    let (client, connection) = config.connect(NoTls).await.map_err(database)?;
    tokio::spawn(async move {
        let _ = connection.await;
    });
    let row = client
        .query_one(
            "SELECT current_user, rolsuper, rolbypassrls FROM pg_roles WHERE rolname=current_user",
            &[],
        )
        .await
        .map_err(database)?;
    let expected = match role {
        Role::Producer => "jarvis_app_runtime",
        Role::Worker => "jarvis_worker_runtime",
    };
    if row.get::<_, String>(0) != expected || row.get::<_, bool>(1) || row.get::<_, bool>(2) {
        return Err(Error::Database);
    }
    Ok(client)
}
/// Runs one transaction on the held connection and opens a new connection when the old one is
/// gone. Only a failed BEGIN is tried again, so a lost COMMIT answer never repeats the work.
macro_rules! with_tx {
    ($self:expr, |$tx:ident| $body:block) => {{
        let mut slot = $self.client.lock().await;
        let mut out = Err(Error::Database);
        for attempt in 0..2 {
            let reused = slot.as_ref().is_some_and(|c| !c.is_closed());
            if !reused {
                *slot = Some(open_client(&$self.config, $self.role).await?);
            }
            let $tx = match slot
                .as_mut()
                .expect("client is connected")
                .transaction()
                .await
            {
                Ok(tx) => tx,
                Err(err) => {
                    let broken =
                        slot.as_ref().is_some_and(Client::is_closed) || is_connection_error(&err);
                    if broken {
                        *slot = None;
                        if reused && attempt == 0 {
                            continue;
                        }
                    }
                    return Err(database(err));
                }
            };
            let result: Result<_, TxError> = async { $body }.await;
            match result {
                Ok(value) => {
                    out = Ok(value);
                    break;
                }
                Err(TxError::Db(err)) => {
                    if slot.as_ref().is_some_and(Client::is_closed) || is_connection_error(&err) {
                        *slot = None;
                    }
                    return Err(database(err));
                }
                Err(TxError::App(err)) => {
                    if slot.as_ref().is_some_and(Client::is_closed) {
                        *slot = None;
                    }
                    return Err(err);
                }
            }
        }
        out
    }};
}
impl Queue {
    pub async fn connect(url: &str, role: Role, specs: Vec<QueueSpec>) -> Result<Self, Error> {
        let mut declared = BTreeMap::new();
        for spec in specs {
            spec.validate()?;
            if declared.insert(spec.name.clone(), spec).is_some() {
                return Err(Error::InvalidDeclaration);
            }
        }
        let config: Config = url.parse().map_err(database)?;
        let client = open_client(&config, role).await?;
        Ok(Self {
            config,
            client: Mutex::new(Some(client)),
            specs: declared,
            role,
            last_sweep: std::sync::Mutex::new(None),
        })
    }
    fn spec(&self, name: &str) -> Result<&QueueSpec, Error> {
        self.specs.get(name).ok_or(Error::InvalidDeclaration)
    }
    /// Runs one statement and tries once more on a new connection if the old one was gone. Every
    /// caller passes a statement that is safe to repeat.
    async fn execute_retry(
        &self,
        sql: &str,
        params: &[&(dyn tokio_postgres::types::ToSql + Sync)],
    ) -> Result<u64, Error> {
        let mut slot = self.client.lock().await;
        for attempt in 0..2 {
            let reused = slot.as_ref().is_some_and(|c| !c.is_closed());
            if !reused {
                *slot = Some(open_client(&self.config, self.role).await?);
            }
            let result = slot
                .as_ref()
                .expect("client is connected")
                .execute(sql, params)
                .await;
            match result {
                Ok(count) => return Ok(count),
                Err(err) => {
                    let broken =
                        slot.as_ref().is_some_and(Client::is_closed) || is_connection_error(&err);
                    if broken {
                        *slot = None;
                        if reused && attempt == 0 {
                            continue;
                        }
                    }
                    return Err(database(err));
                }
            }
        }
        Err(Error::Database)
    }
    pub async fn enqueue(
        &self,
        actor: Actor,
        name: &str,
        payload: Value,
        key: Uuid,
        at: DateTime<Utc>,
    ) -> Result<Option<Uuid>, Error> {
        let spec = self.spec(name)?;
        let metadata = spec.parse_payload(payload)?;
        if metadata.actor_user_id() != actor.user_id() {
            return Err(Error::InvalidPayload);
        }
        with_tx!(self, |tx| {
            scope(&tx, actor).await?;
            let id = insert(&tx, spec, &metadata, key, at).await?;
            tx.commit().await?;
            Ok(id)
        })
    }
    pub async fn claim(&self) -> Result<Option<ClaimedJob>, Error> {
        if self.role != Role::Worker {
            return Err(Error::Unavailable);
        }
        let names: Vec<String> = self.specs.keys().cloned().collect();
        with_tx!(self, |tx| {
            // Expired claims are fenced. Attempts count starts, so retryLimit is additional starts.
            tx.execute("UPDATE moss_queue.jobs SET state=CASE WHEN attempts>retry_limit THEN 'failed' ELSE 'pending' END, run_at=clock_timestamp()+make_interval(secs=>least(86400, retry_delay_seconds * CASE WHEN retry_backoff THEN power(2,least(attempts-1,16)) ELSE 1 END)::integer), lease_token=NULL, lease_until=NULL, failure_code='lease-expired' WHERE state='running' AND lease_until<=clock_timestamp() AND queue=ANY($1)",&[&names]).await?;
            let token = Uuid::new_v4();
            let row=tx.query_opt("WITH candidate AS (SELECT id FROM moss_queue.jobs WHERE state='pending' AND run_at<=clock_timestamp() AND queue=ANY($1) ORDER BY run_at,id FOR UPDATE SKIP LOCKED LIMIT 1) UPDATE moss_queue.jobs j SET state='running',attempts=attempts+1,lease_token=$2,lease_until=clock_timestamp()+make_interval(secs=>lease_seconds) FROM candidate c WHERE j.id=c.id RETURNING j.id,j.actor_user_id,j.queue,j.payload",&[&names,&token]).await?;
            let Some(row) = row else {
                tx.commit().await?;
                return Ok(None);
            };
            let id: Uuid = row.get(0);
            let actor_id: Uuid = row.get(1);
            let name: String = row.get(2);
            let spec = self.spec(&name)?;
            let parsed = spec.parse_payload(row.get(3));
            let metadata = match parsed {
                Ok(p) if p.actor_user_id() == actor_id => p,
                _ => {
                    tx.execute("UPDATE moss_queue.jobs SET state='failed',failure_code='invalid-payload',lease_token=NULL,lease_until=NULL WHERE id=$1",&[&id]).await?;
                    tx.commit().await?;
                    return Err(TxError::App(Error::InvalidPayload));
                }
            };
            tx.commit().await?;
            Ok(Some(ClaimedJob {
                id,
                actor: Actor::from_authenticated_session(actor_id, Uuid::new_v4()),
                metadata,
                token,
                lease_seconds: spec.lease_seconds,
            }))
        })
    }
    pub async fn renew(&self, job: &ClaimedJob) -> Result<(), Error> {
        let count = self
            .execute_retry(
                "UPDATE moss_queue.jobs SET lease_until=clock_timestamp()+make_interval(secs=>lease_seconds) WHERE id=$1 AND lease_token=$2 AND state='running' AND lease_until>clock_timestamp()",
                &[&job.id, &job.token],
            )
            .await?;
        if count == 1 {
            Ok(())
        } else {
            Err(Error::StaleLease)
        }
    }
    pub async fn finish(&self, job: &ClaimedJob, success: bool) -> Result<(), Error> {
        let count = self
            .execute_retry(
                "UPDATE moss_queue.jobs SET state=CASE WHEN $3 THEN 'completed' WHEN attempts>retry_limit THEN 'failed' ELSE 'pending' END, run_at=clock_timestamp()+make_interval(secs=>least(86400,retry_delay_seconds * CASE WHEN retry_backoff THEN power(2,least(attempts-1,16)) ELSE 1 END)::integer), failure_code=CASE WHEN $3 THEN NULL ELSE 'handler' END,lease_until=NULL,lease_token=NULL WHERE id=$1 AND lease_token=$2 AND state='running' AND lease_until>clock_timestamp()",
                &[&job.id, &job.token, &success],
            )
            .await?;
        if count == 1 {
            Ok(())
        } else {
            Err(Error::StaleLease)
        }
    }
    pub async fn run_one(&self, handler: &dyn JobHandler) -> Result<bool, Error> {
        let Some(job) = self.claim().await? else {
            // Idle is the cheap moment to clear finished rows. A failed sweep never stops work.
            let _ = self.sweep_finished().await;
            return Ok(false);
        };
        let execution = handler.execute_in_data_context(job.actor, &job.metadata);
        tokio::pin!(execution);
        let mut heartbeat = tokio::time::interval(std::time::Duration::from_millis(
            u64::from(job.lease_seconds) * 1000 / 3,
        ));
        heartbeat.tick().await;
        let result = loop {
            tokio::select! {
                result = &mut execution => break result,
                _ = heartbeat.tick() => self.renew(&job).await?,
            }
        };
        self.finish(&job, result.is_ok()).await?;
        Ok(true)
    }
    /// Deletes one bounded batch of rows that have outlived their keep time, for the queues this
    /// handle declares. Finished rows (completed, failed for good or cancelled) go after their own
    /// retention. Rows still waiting to start go 14 days after their first run time. Running rows
    /// are never touched. Returns the number deleted. Safe to repeat.
    pub async fn purge_finished(&self, batch: i64) -> Result<u64, Error> {
        if self.role != Role::Worker {
            return Err(Error::Unavailable);
        }
        let names: Vec<String> = self.specs.keys().cloned().collect();
        self.execute_retry(
            "DELETE FROM moss_queue.jobs WHERE id IN (SELECT id FROM moss_queue.jobs WHERE queue=ANY($1) AND ((state IN ('completed','failed','cancelled') AND finished_at IS NOT NULL AND finished_at + make_interval(secs=>retention_seconds) <= clock_timestamp()) OR (state='pending' AND expires_at <= clock_timestamp())) ORDER BY id LIMIT $2 FOR UPDATE SKIP LOCKED)",
            &[&names, &batch],
        )
        .await
    }
    /// Runs `purge_finished` in batches, at most once a minute per handle. The first call
    /// runs at once.
    pub async fn sweep_finished(&self) -> Result<u64, Error> {
        {
            let mut last = self.last_sweep.lock().map_err(|_| Error::Unavailable)?;
            if last.is_some_and(|at| at.elapsed() < SWEEP_EVERY) {
                return Ok(0);
            }
            *last = Some(std::time::Instant::now());
        }
        let mut total = 0;
        for _ in 0..PURGE_BATCHES_PER_SWEEP {
            let n = self.purge_finished(PURGE_BATCH).await?;
            total += n;
            if n < PURGE_BATCH as u64 {
                break;
            }
        }
        Ok(total)
    }
    #[allow(
        clippy::too_many_arguments,
        reason = "Keep the existing scheduling API"
    )]
    pub async fn schedule(
        &self,
        actor: Actor,
        id: Uuid,
        name: &str,
        payload: Value,
        expression: &str,
        timezone: &str,
        after: DateTime<Utc>,
    ) -> Result<(), Error> {
        let spec = self.spec(name)?;
        let metadata = spec.parse_payload(payload)?;
        if metadata.actor_user_id() != actor.user_id() {
            return Err(Error::InvalidPayload);
        }
        let at = next_occurrence(expression, timezone, after)?;
        let payload = serde_json::to_value(metadata).map_err(|_| Error::InvalidPayload)?;
        with_tx!(self, |tx| {
            scope(&tx, actor).await?;
            tx.execute("INSERT INTO moss_queue.schedules(id,actor_user_id,queue,payload,cron,timezone,next_at) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(id) DO UPDATE SET queue=excluded.queue,payload=excluded.payload,cron=excluded.cron,timezone=excluded.timezone,next_at=excluded.next_at,disabled_reason=NULL",&[&id,&actor.user_id(),&name,&payload,&expression,&timezone,&at]).await?;
            tx.commit().await?;
            Ok(())
        })
    }
    /// Like `schedule`, but a repeat with the same cron and timezone keeps the saved next run, so
    /// reopening the app never pushes a pending run further out.
    #[allow(
        clippy::too_many_arguments,
        reason = "Keep the existing scheduling API"
    )]
    pub async fn ensure_schedule(
        &self,
        actor: Actor,
        id: Uuid,
        name: &str,
        payload: Value,
        expression: &str,
        timezone: &str,
        after: DateTime<Utc>,
    ) -> Result<(), Error> {
        let spec = self.spec(name)?;
        let metadata = spec.parse_payload(payload)?;
        if metadata.actor_user_id() != actor.user_id() {
            return Err(Error::InvalidPayload);
        }
        let at = next_occurrence(expression, timezone, after)?;
        let payload = serde_json::to_value(metadata).map_err(|_| Error::InvalidPayload)?;
        with_tx!(self, |tx| {
            scope(&tx, actor).await?;
            tx.execute("INSERT INTO moss_queue.schedules(id,actor_user_id,queue,payload,cron,timezone,next_at) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(id) DO UPDATE SET queue=excluded.queue,payload=excluded.payload,cron=excluded.cron,timezone=excluded.timezone,next_at=CASE WHEN moss_queue.schedules.cron=excluded.cron AND moss_queue.schedules.timezone=excluded.timezone AND moss_queue.schedules.disabled_reason IS NULL THEN moss_queue.schedules.next_at ELSE excluded.next_at END,disabled_reason=NULL",&[&id,&actor.user_id(),&name,&payload,&expression,&timezone,&at]).await?;
            tx.commit().await?;
            Ok(())
        })
    }
    pub async fn unschedule(&self, actor: Actor, id: Uuid) -> Result<bool, Error> {
        if self.role != Role::Producer {
            return Err(Error::Unavailable);
        }
        with_tx!(self, |tx| {
            scope(&tx, actor).await?;
            let count = tx
                .execute("DELETE FROM moss_queue.schedules WHERE id=$1", &[&id])
                .await?;
            tx.commit().await?;
            Ok(count == 1)
        })
    }
    /// Missed occurrences coalesce to one job. Invalid rows are quarantined independently.
    pub async fn tick(&self) -> Result<u64, Error> {
        if self.role != Role::Worker {
            return Err(Error::Unavailable);
        }
        let names: Vec<String> = self.specs.keys().cloned().collect();
        with_tx!(self, |tx| {
            let now: DateTime<Utc> = tx.query_one("SELECT clock_timestamp()", &[]).await?.get(0);
            let rows=tx.query("SELECT id,actor_user_id,queue,payload,cron,timezone,next_at FROM moss_queue.schedules WHERE disabled_reason IS NULL AND next_at<=$2 AND queue=ANY($1) ORDER BY next_at,id FOR UPDATE SKIP LOCKED LIMIT 100",&[&names,&now]).await?;
            let mut enqueued = 0;
            for row in &rows {
                let id: Uuid = row.get(0);
                let actor_id: Uuid = row.get(1);
                let name: String = row.get(2);
                let at: DateTime<Utc> = row.get(6);
                let spec = self.spec(&name)?;
                let payload = match spec.parse_payload(row.get(3)) {
                    Ok(payload) if payload.actor_user_id() == actor_id => payload,
                    _ => {
                        tx.execute("UPDATE moss_queue.schedules SET disabled_reason='invalid-payload' WHERE id=$1", &[&id]).await?;
                        continue;
                    }
                };
                let next = match next_occurrence(
                    &row.get::<_, String>(4),
                    &row.get::<_, String>(5),
                    at.max(now),
                ) {
                    Ok(next) => next,
                    Err(_) => {
                        tx.execute("UPDATE moss_queue.schedules SET disabled_reason='invalid-schedule' WHERE id=$1", &[&id]).await?;
                        continue;
                    }
                };
                let key = Uuid::new_v5(&id, at.to_rfc3339().as_bytes());
                enqueued += u64::from(insert(&tx, spec, &payload, key, at).await?.is_some());
                tx.execute(
                    "UPDATE moss_queue.schedules SET next_at=$2 WHERE id=$1",
                    &[&id, &next],
                )
                .await?;
            }
            tx.commit().await?;
            Ok(enqueued)
        })
    }
}
async fn scope(tx: &Transaction<'_>, actor: Actor) -> Result<(), TxError> {
    tx.query_one(
        "SELECT set_config('app.actor_user_id',$1,true),set_config('app.request_id',$2,true)",
        &[
            &actor.user_id().to_string(),
            &actor.request_id().to_string(),
        ],
    )
    .await?;
    Ok(())
}
async fn insert(
    tx: &Transaction<'_>,
    spec: &QueueSpec,
    payload: &Metadata,
    key: Uuid,
    at: DateTime<Utc>,
) -> Result<Option<Uuid>, TxError> {
    let value = serde_json::to_value(payload).map_err(|_| Error::InvalidPayload)?;
    let id = Uuid::new_v4();
    let row=tx.query_opt("INSERT INTO moss_queue.jobs(id,actor_user_id,queue,idempotency_key,payload,run_at,retry_limit,retry_delay_seconds,retry_backoff,lease_seconds,retention_seconds) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) ON CONFLICT(actor_user_id,queue,idempotency_key) DO NOTHING RETURNING id",&[&id,&payload.actor_user_id(),&spec.name,&key,&value,&at,&(spec.retry_limit as i32),&(spec.retry_delay_seconds as i32),&spec.retry_backoff,&(spec.lease_seconds as i32),&(spec.retention_seconds as i32)]).await?;
    Ok(row.map(|r| r.get(0)))
}
pub fn next_occurrence(
    expression: &str,
    timezone: &str,
    after: DateTime<Utc>,
) -> Result<DateTime<Utc>, Error> {
    if expression.split_whitespace().count() != 5 {
        return Err(Error::InvalidDeclaration);
    }
    let cron = cron::Schedule::from_str(&format!("0 {expression} *"))
        .map_err(|_| Error::InvalidDeclaration)?;
    let tz = chrono_tz::Tz::from_str(timezone).map_err(|_| Error::InvalidDeclaration)?;
    cron.after(&after.with_timezone(&tz))
        .next()
        .map(|at| at.with_timezone(&Utc))
        .ok_or(Error::InvalidDeclaration)
}
