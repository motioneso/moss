//! Phase 2b queue adapter. Guests supply typed parameters, never an actor or payload envelope.
use crate::{
    manifest::{Manifest, ParameterKind},
    runtime::{CallScope, Ports, Request},
    store::Installer,
    worker::{classify_call_error, PassErrorKind, PassFailure},
};
use anyhow::{ensure, Context, Result};
use moss_platform_contracts::{Actor, ParamSchema, QueueSpec};
use moss_platform_jobs::{Queue, Role};
use safety_core::{
    db::{DataContext, Database},
    secret::Secret,
};
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::runtime::Runtime;
pub const MIGRATION: &str = include_str!("../sql/0003_queue_join.sql");
/// The queue tables the module host needs, for installers that prepare a database.
pub const QUEUE_MIGRATION: &str = moss_platform_jobs::MIGRATION;
/// Adds finished-job retention to a queue table made before it existed. Safe to repeat.
pub const QUEUE_RETENTION_MIGRATION: &str = moss_platform_jobs::RETENTION_MIGRATION;
/// Adds the cancelled job state to a queue table made before it existed. Safe to repeat.
pub const QUEUE_CANCELLED_MIGRATION: &str = moss_platform_jobs::CANCELLED_MIGRATION;
/// Adds expiry of never-started rows to a queue table made before it existed. Safe to repeat.
pub const QUEUE_EXPIRY_MIGRATION: &str = moss_platform_jobs::EXPIRY_MIGRATION;
pub fn module_key(id: &str) -> String {
    format!("m-{}", &crate::trust::digest(id.as_bytes())[..32])
}
pub fn manifest_hash(manifest: &Manifest) -> String {
    let mut value = serde_json::to_value(manifest).expect("manifest");
    // PostgreSQL jsonb normalizes object order, while serde_json may preserve insertion
    // order through a transitive feature. Identity must survive both representations.
    value.sort_all_objects();
    format!(
        "sha256:{}",
        crate::trust::digest(&serde_json::to_vec(&value).expect("manifest"))
    )
}
pub fn specs(manifest: &Manifest) -> Vec<QueueSpec> {
    let module = module_key(&manifest.id);
    manifest
        .jobs
        .iter()
        .map(|(name, fields)| {
            let queue = format!("{module}.{name}");
            QueueSpec {
                name: queue.clone(),
                module_id: module.clone(),
                job_kinds: vec![queue],
                params_schema: Some(ParamSchema::Object {
                    fields: fields
                        .iter()
                        .map(|(k, v)| {
                            (
                                k.clone(),
                                match v {
                                    ParameterKind::Id => ParamSchema::Uuid,
                                    ParameterKind::Flag => ParamSchema::Boolean,
                                    ParameterKind::Count => ParamSchema::Integer {
                                        min: 0,
                                        max: 1_000_000,
                                    },
                                    ParameterKind::Choice(choices) => ParamSchema::Enum {
                                        values: choices.iter().cloned().collect(),
                                    },
                                },
                            )
                        })
                        .collect(),
                }),
                retry_limit: manifest.job_retries.get(name).copied().unwrap_or(3),
                retry_delay_seconds: manifest.job_retry_delays.get(name).copied().unwrap_or(10),
                retry_backoff: !manifest.job_fixed_retry_delays.contains(name),
                lease_seconds: 60,
                retention_seconds: manifest
                    .job_retentions
                    .get(name)
                    .copied()
                    .unwrap_or(moss_platform_contracts::DEFAULT_RETENTION_SECONDS),
            }
        })
        .collect()
}
fn actor(scope: &CallScope) -> Actor {
    Actor::from_authenticated_session(scope.access().actor_user_id(), uuid::Uuid::new_v4())
}
pub struct JobPorts {
    runtime: Runtime,
    producer: Secret,
    delayed_producer: crate::producer_queue::ProducerQueue,
    app: Database,
    next: Arc<dyn Ports>,
}
impl JobPorts {
    pub(crate) fn runtime(&self) -> &Runtime {
        &self.runtime
    }
    pub(crate) fn app(&self) -> &Database {
        &self.app
    }
    pub fn new(producer: Secret, app: Database, next: Arc<dyn Ports>) -> Result<Self> {
        Ok(Self {
            runtime: Runtime::new()?,
            producer,
            delayed_producer: Default::default(),
            app,
            next,
        })
    }
}
/// One stable schedule row per account, queue and key.
fn schedule_id(scope: &CallScope, queue: &str, key: &str) -> uuid::Uuid {
    use sha2::Digest;
    let mut hash = sha2::Sha256::new();
    for part in [
        module_key(&scope.module().id).as_str(),
        &scope.access().actor_user_id().to_string(),
        queue,
        key,
    ] {
        hash.update((part.len() as u64).to_be_bytes());
        hash.update(part.as_bytes());
    }
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&hash.finalize()[..16]);
    uuid::Builder::from_random_bytes(bytes).into_uuid()
}
/// The operations that add a one-off job, as opposed to a schedule.
pub(crate) fn enqueues(operation: &str) -> bool {
    matches!(
        operation,
        "enqueue" | "enqueue-options" | "enqueue-after-commit"
    )
}
fn envelope(scope: &CallScope, spec: &QueueSpec, params: &Value) -> Value {
    json!({
        "actorUserId": scope.access().actor_user_id(),
        "moduleId": module_key(&scope.module().id),
        "manifestHash": manifest_hash(scope.module()),
        "jobKind": spec.name,
        "params": params,
    })
}
fn shape(row: &tokio_postgres::Row) -> Value {
    json!({"id":row.get::<_,uuid::Uuid>(0),"state":row.get::<_,String>(1),"params":row.get::<_,Value>(2)["params"]})
}
/// Row security on the queue limits every answer to the caller's own rows.
async fn read_job(
    db: &tokio_postgres::Client,
    spec: &QueueSpec,
    parameters: &Value,
) -> Result<Value> {
    let row = match parameters["id"].as_str() {
        Some(id) => {
            let id: uuid::Uuid = id.parse()?;
            db.query_opt(
                "SELECT id,state,payload FROM moss_queue.jobs WHERE queue=$1 AND id=$2",
                &[&spec.name, &id],
            )
            .await?
        }
        None => {
            let key: uuid::Uuid = parameters["idempotencyKey"]
                .as_str()
                .context("Job id required")?
                .parse()?;
            db.query_opt(
                "SELECT id,state,payload FROM moss_queue.jobs WHERE queue=$1 AND idempotency_key=$2",
                &[&spec.name, &key],
            )
            .await?
        }
    };
    Ok(json!({"job":row.as_ref().map(shape)}))
}
async fn list_open(db: &tokio_postgres::Client, spec: &QueueSpec) -> Result<Value> {
    let rows = db
        .query(
            "SELECT id,state,payload FROM moss_queue.jobs WHERE queue=$1 AND state IN ('pending','running') ORDER BY run_at,id LIMIT 100",
            &[&spec.name],
        )
        .await?;
    Ok(json!({"jobs":rows.iter().map(shape).collect::<Vec<_>>()}))
}
async fn cancel_job(
    db: &tokio_postgres::Client,
    spec: &QueueSpec,
    parameters: &Value,
) -> Result<Value> {
    let id: uuid::Uuid = parameters["id"]
        .as_str()
        .context("Job id required")?
        .parse()?;
    let changed = db
        .execute(
            "UPDATE moss_queue.jobs SET state='cancelled',lease_token=NULL,lease_until=NULL WHERE id=$1 AND queue=$2 AND state='pending'",
            &[&id, &spec.name],
        )
        .await?;
    Ok(json!({"cancelled":changed==1}))
}
/// Runs one operation on the invocation's own transaction. A new job then commits with the rows
/// it is about, and a lookup sees a job the same invocation added.
async fn in_call_transaction(
    db: &tokio_postgres::Client,
    scope: &CallScope,
    spec: &QueueSpec,
    request: &Request,
) -> Result<Value> {
    let operation = request.operation.as_str();
    match operation {
        "read" => return read_job(db, spec, &request.parameters).await,
        "list-open" => return list_open(db, spec).await,
        "cancel" => return cancel_job(db, spec, &request.parameters).await,
        _ => {}
    }
    let (params, key, at) = if operation == "enqueue" {
        (
            request.parameters.clone(),
            uuid::Uuid::new_v4(),
            chrono::Utc::now(),
        )
    } else {
        let options = crate::enqueue_options::parse(&request.parameters)?;
        (
            options.params,
            options.idempotency_key,
            options.available_at,
        )
    };
    let id = moss_platform_jobs::enqueue_in_transaction(
        db,
        spec,
        actor(scope),
        envelope(scope, spec, &params),
        key,
        at,
    )
    .await?;
    Ok(if operation == "enqueue-after-commit" {
        json!({"deferred":true})
    } else {
        json!({"id":id})
    })
}
impl Ports for JobPorts {
    fn invoke(&self, scope: &CallScope, port: &str, request: &Request) -> Result<Value> {
        if port != "jobs" {
            return self.next.invoke(scope, port, request);
        }
        // Ports may also be called by trusted native modules: enforce the same boundary here.
        crate::runtime::authorize(scope.module(), port, request)?;
        let spec = specs(scope.module())
            .into_iter()
            .find(|s| s.name == format!("{}.{}", module_key(&scope.module().id), request.resource))
            .context("Unknown queue")?;
        if enqueues(&request.operation)
            || matches!(request.operation.as_str(), "read" | "list-open" | "cancel")
        {
            if let Some(session) = crate::transactional_database::open_call_session(scope)? {
                let mut session = session
                    .lock()
                    .map_err(|_| anyhow::anyhow!("Database invocation busy"))?;
                return self.runtime.block_on(session.step(scope, async |cx| {
                    in_call_transaction(cx.db(), scope, &spec, request).await
                }));
            }
        }
        // Without a transaction to join, every operation commits on its own connection.
        self.runtime.block_on(async {
            match request.operation.as_str() {
                "enqueue"=> {
                    let queue=Queue::connect(self.producer.expose_secret(),Role::Producer,vec![spec.clone()]).await?;
                    let payload=envelope(scope,&spec,&request.parameters);
                    let id=queue.enqueue(actor(scope),&spec.name,payload,uuid::Uuid::new_v4(),chrono::Utc::now()).await?;
                    Ok(json!({"id":id}))
                }
                "enqueue-options" => {
                    let options = crate::enqueue_options::parse(&request.parameters)?;
                    let queue = self.delayed_producer.get(
                        self.producer.expose_secret(), scope,
                    ).await?;
                    let payload = envelope(scope, &spec, &options.params);
                    let result = queue.enqueue(
                        actor(scope), &spec.name, payload,
                        options.idempotency_key, options.available_at,
                    ).await;
                    if result.is_err() {
                        // A lost connection is replaced on the next explicit attempt.
                        // Never replay a send whose commit outcome may be unknown.
                        self.delayed_producer.discard(&queue).await;
                    }
                    Ok(json!({"id": result?}))
                }
                "schedule"=> {
                    let queue=Queue::connect(self.producer.expose_secret(),Role::Producer,vec![spec.clone()]).await?;
                    let payload=envelope(scope,&spec,&request.parameters["params"]);
                    // A key makes the schedule one stable row per account, queue and key, so repeated
                    // reconciles replace it instead of adding another.
                    let id=match request.parameters["key"].as_str(){
                        Some(key)=>schedule_id(scope,&spec.name,key),
                        None=>uuid::Uuid::new_v4(),
                    };
                    // With keepExisting an already-scheduled job keeps its next run time, so frequent
                    // callers cannot keep pushing the run past its due time.
                    if request.parameters["keepExisting"].as_bool()==Some(true){
                        let cx=DataContext::open(&self.app,scope.access()).await.map_err(|_|anyhow::anyhow!("Cannot open the schedule context"))?;
                        let found=cx.db().query_opt("SELECT 1 FROM moss_queue.schedules WHERE id=$1 AND queue=$2 AND disabled_reason IS NULL",&[&id,&spec.name]).await?;
                        cx.commit().await.map_err(|_|anyhow::anyhow!("Cannot close the schedule context"))?;
                        if found.is_some(){return Ok(json!({"id":id}));}
                    }
                    queue.schedule(actor(scope),id,&spec.name,payload,request.parameters["cron"].as_str().context("Cron required")?,request.parameters["timezone"].as_str().context("Timezone required")?,chrono::Utc::now()).await?;
                    Ok(json!({"id":id}))
                }
                "read"|"list-open"|"read-schedule"=> {
                    let cx=DataContext::open(&self.app,scope.access()).await.map_err(|_|anyhow::anyhow!("Cannot open the job read context"))?;
                    let answer=match request.operation.as_str(){
                        "read"=>read_job(cx.db(),&spec,&request.parameters).await?,
                        "list-open"=>list_open(cx.db(),&spec).await?,
                        _=>{
                            let key=request.parameters["key"].as_str().context("Schedule key required")?;
                            let id=schedule_id(scope,&spec.name,key);
                            let row=cx.db().query_opt("SELECT timezone,cron FROM moss_queue.schedules WHERE id=$1 AND queue=$2 AND disabled_reason IS NULL",&[&id,&spec.name]).await?;
                            json!({"schedule":row.map(|r|json!({"timezone":r.get::<_,String>(0),"cron":r.get::<_,String>(1)}))})
                        }
                    };
                    cx.commit().await.map_err(|_|anyhow::anyhow!("Cannot close the job read context"))?;
                    Ok(answer)
                }
                "unschedule"=> {
                    let id:uuid::Uuid=request.parameters["id"].as_str().context("Schedule id required")?.parse()?;
                    let cx=DataContext::open(&self.app,scope.access()).await.map_err(|_|anyhow::anyhow!("Cannot open the schedule context"))?;
                    let changed=cx.db().execute("DELETE FROM moss_queue.schedules WHERE id=$1 AND queue=$2",&[&id,&spec.name]).await?;
                    cx.commit().await.map_err(|_|anyhow::anyhow!("Cannot commit schedule cancellation"))?;
                    Ok(json!({"cancelled":changed==1}))
                }
                "cancel"=> {
                    let cx=DataContext::open(&self.app,scope.access()).await.map_err(|_|anyhow::anyhow!("Cannot open the job context"))?;
                    let answer=cancel_job(cx.db(),&spec,&request.parameters).await?;
                    cx.commit().await.map_err(|_|anyhow::anyhow!("Cannot commit cancellation"))?;
                    Ok(answer)
                }
                _=>anyhow::bail!("Unknown job operation"),
            }
        })
    }
}
impl Installer {
    /// Enqueues a single module job from host-side background services (such as the IMAP IDLE
    /// watcher). Uses the active installed manifest so parameters are validated against the
    /// module's declared schema (metadata-only, never secrets or private content).
    /// Must be called from a blocking thread (not directly on an async worker thread), matching
    /// `run_job`.
    pub fn enqueue_module_job(
        &self,
        producer: &Secret,
        module_id: &str,
        queue_name: &str,
        actor_user_id: uuid::Uuid,
        params: Value,
    ) -> Result<Option<uuid::Uuid>> {
        let manifest = {
            let state = self.catalog.load()?;
            let installed = state
                .installed
                .get(module_id)
                .context("Module is not installed")?;
            ensure!(!installed.is_blocked(), "Module is blocked");
            installed.manifest.clone()
        };
        crate::runtime::authorize_job(&manifest, queue_name, &params)?;
        let full_name = format!("{}.{queue_name}", module_key(&manifest.id));
        let spec = specs(&manifest)
            .into_iter()
            .find(|s| s.name == full_name)
            .context("Unknown module queue")?;
        let runtime = Runtime::new()?;
        let id = runtime.block_on(async {
            let queue =
                Queue::connect(producer.expose_secret(), Role::Producer, vec![spec.clone()])
                    .await?;
            let payload = json!({
                "actorUserId": actor_user_id,
                "moduleId": module_key(&manifest.id),
                "manifestHash": manifest_hash(&manifest),
                "jobKind": spec.name,
                "params": params,
            });
            queue
                .enqueue(
                    Actor::from_authenticated_session(actor_user_id, uuid::Uuid::new_v4()),
                    &spec.name,
                    payload,
                    uuid::Uuid::new_v4(),
                    chrono::Utc::now(),
                )
                .await
        })?;
        Ok(id)
    }

    /// Run on a bounded blocking executor. The read fence covers claim through completion,
    /// so an upgrade waits for this invocation, including its Phase 2b lease update.
    pub fn run_job(&self, worker: &Secret) -> Result<bool> {
        let _fence = self
            .fence
            .read()
            .map_err(|_| anyhow::anyhow!("Module changes are busy"))
            .context(PassFailure::host(PassErrorKind::HostBusy))?;
        let _disk = self
            .disk_lock(false)
            .context(PassFailure::host(PassErrorKind::HostBusy))?;
        if self.root.path().join("operation.json").exists() {
            return Err(anyhow::anyhow!("Recovery is pending")
                .context(PassFailure::host(PassErrorKind::RecoveryPending)));
        }
        let state = self
            .catalog
            .load()
            .context(PassFailure::host(PassErrorKind::CatalogLoad))?;
        let warm = self
            .warm
            .read()
            .map_err(|_| anyhow::anyhow!("Warm-up state is busy"))
            .context(PassFailure::host(PassErrorKind::HostBusy))?
            .clone();
        let deps: crate::warmup::Dependencies = state
            .installed
            .values()
            .filter(|m| !m.is_blocked())
            .map(|m| {
                let calls = m
                    .manifest
                    .requires
                    .keys()
                    .chain(m.manifest.optional_requires.keys())
                    .filter(|id| state.installed.get(*id).is_some_and(|d| !d.is_blocked()))
                    .cloned()
                    .collect();
                (m.manifest.id.clone(), calls)
            })
            .collect();
        // While start-up compilation runs, only modules already compiled get jobs.
        let declarations: Vec<_> = state
            .installed
            .values()
            .filter(|m| !m.is_blocked())
            .filter(|m| crate::warmup::ready(&deps, warm.as_ref(), &m.manifest.id))
            .flat_map(|m| specs(&m.manifest))
            .collect();
        let runtime = Runtime::new().context(PassFailure::host(PassErrorKind::RuntimeInit))?;
        let queue = runtime
            .block_on(Queue::connect(
                worker.expose_secret(),
                Role::Worker,
                declarations,
            ))
            .context(PassFailure::host(PassErrorKind::QueueConnect))?;
        // Scheduling belongs to the server worker, not a connected desktop page. Use the
        // same active declarations and database fences for ticking and claiming work.
        runtime
            .block_on(queue.tick())
            .context(PassFailure::host(PassErrorKind::QueueTick))?;
        // Finished rows past their retention go first; a failed sweep never blocks the job.
        let _ = runtime.block_on(queue.sweep_finished());
        // Paused modules' rows are hidden from the worker role, so the host clears them itself.
        let _ = self.lifecycle.sweep_paused_jobs();
        let Some(job) = runtime
            .block_on(queue.claim())
            .context(PassFailure::host(PassErrorKind::QueueClaim))?
        else {
            return Ok(false);
        };
        let envelope = serde_json::to_value(&job.metadata)
            .context(PassFailure::host(PassErrorKind::InvalidJobEnvelope))?;
        let module = state
            .installed
            .values()
            .find(|m| module_key(&m.manifest.id) == envelope["moduleId"].as_str().unwrap_or(""))
            .context("The job's module is not active")
            .context(PassFailure::host(PassErrorKind::ModuleInactive))?;
        let module_id = &module.manifest.id;
        let module_prefix = format!("{}.", module_key(module_id));
        let raw_local = job.metadata.job_kind().strip_prefix(&module_prefix);
        let declared_job = raw_local
            .and_then(|local| module.manifest.jobs.get_key_value(local))
            .map(|(name, _)| name.as_str());
        let reached = std::cell::Cell::new(false);
        // The turn's start, in microseconds since the epoch, so a module can tell whether it took
        // a claim during the turn that failed.
        let turn_started = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_micros() as u64);
        let result = (|| {
            if envelope["manifestHash"] != manifest_hash(&module.manifest) {
                return Err(
                    anyhow::anyhow!("The queued module version changed").context(
                        PassFailure::for_module(
                            module_id,
                            declared_job,
                            PassErrorKind::VersionChanged,
                        ),
                    ),
                );
            }
            let params = job.metadata.params().cloned().unwrap_or_else(|| json!({}));
            let local =
                raw_local
                    .context("Unknown module queue")
                    .context(PassFailure::for_module(
                        module_id,
                        None,
                        PassErrorKind::UnknownQueue,
                    ))?;
            crate::runtime::authorize_job(&module.manifest, local, &params).map_err(|err| {
                let kind = if declared_job.is_some() {
                    PassErrorKind::UnauthorizedJob
                } else {
                    PassErrorKind::UnknownQueue
                };
                err.context(PassFailure::for_module(module_id, declared_job, kind))
            })?;
            reached.set(true);
            self.call_unfenced(
                module_id,
                access_context::AccessContext::new(
                    job.actor.user_id(),
                    job.actor.request_id().to_string(),
                ),
                "job",
                &json!({"queue":local,"parameters":params}).to_string(),
            )
            .map(|_| ())
            .map_err(|err| {
                let kind = classify_call_error(&err);
                err.context(PassFailure::for_module(module_id, declared_job, kind))
            })
        })();
        // A failed attempt rolls back its own writes. A module that asked for a notice gets one
        // more call, committed on its own, carrying only the error code the module chose.
        if let Err(error) = &result {
            let local =
                raw_local.filter(|local| module.manifest.job_failure_notices.contains(*local));
            let code = error
                .downcast_ref::<crate::runtime::PublicModuleError>()
                .map(|public| public.0.code.as_str())
                .filter(|code| {
                    code.len() <= 64
                        && code
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                })
                // A fault inside the module's own call that it never reported (a trap, or a database
                // error in another module's call) gets a host-chosen code. Faults before the call
                // (version mismatch, refused parameters) get no notice.
                .or(reached.get().then_some("HostError"));
            if let (Some(local), Some(code)) = (local, code) {
                let params = job.metadata.params().cloned().unwrap_or_else(|| json!({}));
                let _ = self.call_unfenced(
                    module_id,
                    access_context::AccessContext::new(
                        job.actor.user_id(),
                        job.actor.request_id().to_string(),
                    ),
                    "job-failed",
                    &json!({"queue":local,"parameters":params,"error":code,"turnStartedMicros":turn_started}).to_string(),
                );
            }
        }
        runtime
            .block_on(queue.finish(&job, result.is_ok()))
            .context(PassFailure::for_module(
                module_id,
                declared_job,
                PassErrorKind::QueueFinish,
            ))?;
        result?;
        Ok(true)
    }
}

/// Rebind only parameters which still pass the new manifest. Removed or incompatible work
/// ends explicitly; it is never silently run against a different schema. A running row belongs
/// to a run the server stopped, and its lease returns it to the queue later, so it is rebound
/// too.
pub(crate) async fn reconcile(
    db: &tokio_postgres::Client,
    id: &str,
    installed: Option<&crate::store::Installed>,
) -> Result<()> {
    let key = module_key(id);
    if installed.is_none() {
        // A module that is not installed owns no queue. Every row of its queues goes, in any
        // state, as the old app's queue deletion did. The worker role cannot see these rows
        // because the module stays paused, so only this privileged connection can clear them.
        db.execute(
            "DELETE FROM moss_queue.schedules WHERE payload->>'moduleId'=$1",
            &[&key],
        )
        .await?;
        db.execute(
            "DELETE FROM moss_queue.jobs WHERE payload->>'moduleId'=$1",
            &[&key],
        )
        .await?;
        return Ok(());
    }
    for (table, pending) in [
        ("moss_queue.jobs", "state IN ('pending','running')"),
        ("moss_queue.schedules", "disabled_reason IS NULL"),
    ] {
        for row in db
            .query(
                &format!(
                    "SELECT id,payload FROM {table} WHERE payload->>'moduleId'=$1 AND {pending}"
                ),
                &[&key],
            )
            .await?
        {
            let id: uuid::Uuid = row.get(0);
            let mut payload: Value = row.get(1);
            let valid = installed.filter(|m| !m.is_blocked()).is_some_and(|m| {
                let local = payload["jobKind"]
                    .as_str()
                    .and_then(|s| s.strip_prefix(&format!("{key}.")))
                    .unwrap_or("");
                crate::runtime::authorize_job(&m.manifest, local, &payload["params"]).is_ok()
            });
            if valid {
                payload["manifestHash"] =
                    json!(manifest_hash(&installed.expect("active").manifest));
                db.execute(
                    &format!("UPDATE {table} SET payload=$2 WHERE id=$1"),
                    &[&id, &payload],
                )
                .await?;
            } else if table == "moss_queue.jobs" {
                db.execute("UPDATE moss_queue.jobs SET state='failed',failure_code='invalid-payload',lease_token=NULL,lease_until=NULL WHERE id=$1",&[&id]).await?;
            } else {
                db.execute(
                    "UPDATE moss_queue.schedules SET disabled_reason='invalid-payload' WHERE id=$1",
                    &[&id],
                )
                .await?;
            }
        }
    }
    Ok(())
}
