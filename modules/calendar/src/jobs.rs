//! Background jobs. The host captures the actor in the queue envelope, so a job
//! can only touch rows that actor can already see.
use crate::{context, events, execution, operations, Error, Result};
use moss_module_sdk::{query::Filter, query::Query, Host};
use serde::Deserialize;
use serde_json::{json, Value};

pub const CACHE_EVICT: &str = "calendar-cache-evict-event";
pub const DAY_PLAN_APPLY: &str = "calendar-day-plan-apply";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Job {
    queue: String,
    parameters: Value,
}
/// Metadata only: the ids that name one reserved batch. The worker reloads everything else.
#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct ApplyParameters {
    plan_id: String,
    operation_id: String,
    briefing_run_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct EvictParameters {
    target_item_id: String,
}

pub fn handle(host: &impl Host, payload: &str) -> Result<Value> {
    let job: Job = serde_json::from_str(payload)?;
    match job.queue.as_str() {
        CACHE_EVICT => {
            let parameters: EvictParameters = serde_json::from_value(job.parameters)?;
            evict(host, &parameters.target_item_id)
        }
        DAY_PLAN_APPLY => apply(host, serde_json::from_value(job.parameters)?),
        _ => Err(Error::new(404, "Unknown Calendar queue")),
    }
}

/// Executes one reserved automatic batch. A denied batch is a finished job whose report says
/// why. Only an error retries.
fn apply(host: &impl Host, parameters: ApplyParameters) -> Result<Value> {
    if ![&parameters.plan_id, &parameters.operation_id, &parameters.briefing_run_id]
        .iter()
        .all(|id| operations::uuid(id))
    {
        return Err(Error::new(400, "Invalid day plan apply job"));
    }
    // A missing or incompatible Connectors package fails closed before any read or write.
    let accounts = execution::availability(host)
        .map_err(|_| Error::new(503, "day plan apply is unavailable"))?;
    let report = execution::execute(
        host,
        &execution::Input {
            plan_id: &parameters.plan_id,
            idempotency_key: None,
            operation_id: Some(&parameters.operation_id),
            item_ids: None,
            change_auth: None,
            accounts: &accounts,
            automatic: true,
        },
    )?;
    Ok(json!({
        "planId": report["planId"],
        "operationId": report["operationId"],
        "status": report["status"],
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Dispatch {
    plan_id: String,
    operation_id: String,
    briefing_run_id: String,
}

/// Queues the apply job for one reserved batch. Each dispatch gets a fresh queue key, so a
/// repeated dispatch queues another job. The batch's own operation id keeps the writes single.
pub fn dispatch(host: &impl Host, input: Value) -> Result<Value> {
    let input: Dispatch = serde_json::from_value(input)?;
    if ![&input.plan_id, &input.operation_id, &input.briefing_run_id]
        .iter()
        .all(|id| operations::uuid(id))
    {
        return Err(Error::new(400, "Invalid day plan apply dispatch"));
    }
    let now = context(host, "read", "call")?["now"]
        .as_str()
        .ok_or_else(|| Error::new(503, "day plan apply is unavailable"))?
        .to_owned();
    let key = context(host, "uuid", "new")?["id"]
        .as_str()
        .ok_or_else(|| Error::new(503, "day plan apply is unavailable"))?
        .to_owned();
    let sent = host.call(
        "jobs",
        "enqueue-options",
        DAY_PLAN_APPLY,
        json!({
            "params": {
                "plan-id": input.plan_id,
                "operation-id": input.operation_id,
                "briefing-run-id": input.briefing_run_id,
            },
            "idempotencyKey": key,
            "availableAt": now,
        }),
    )?;
    Ok(json!({"queued": sent["id"].is_string()}))
}

/// Removes one cached event of the signed-in person. Also used by the public interface.
pub fn evict(host: &impl Host, id: &str) -> Result<Value> {
    let mut q = Query::select(Filter::eq("id", id));
    q.limit = Some(1);
    if crate::query(host, events::TABLE, &q)?.is_empty() {
        return Ok(json!({"evicted":false}));
    }
    crate::query(
        host,
        events::TABLE,
        &Query::delete(Filter::eq("id", id)),
    )?;
    Ok(json!({"evicted":true}))
}
