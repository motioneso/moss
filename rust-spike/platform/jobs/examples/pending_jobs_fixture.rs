//! Test-only driver for the phase 8 pending-jobs proof. Reads connection strings from the
//! environment and prints one JSON line per step. Never run it against a real install.
use async_trait::async_trait;
use chrono::Utc;
use moss_platform_contracts::{Actor, Error, Metadata, QueueSpec};
use moss_platform_jobs::{import, Queue, Role};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

const HASH: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000000";

fn queue_name(kind: &str) -> Option<String> {
    let (module, queue) = kind.split_once(':')?;
    Some(format!("{module}.{}", queue.replace('.', "-")))
}

fn spec(kind: &str) -> QueueSpec {
    let name = queue_name(kind).unwrap();
    let module = kind.split_once(':').unwrap().0;
    serde_json::from_value(json!({
        "name": name, "moduleId": module, "jobKinds": [name.clone()], "paramsSchema": null,
        "retryLimit": 0, "retryDelaySeconds": 0, "retryBackoff": false, "leaseSeconds": 30
    }))
    .unwrap()
}

struct Counter {
    runs: AtomicU64,
    kinds: Mutex<Vec<String>>,
}
#[async_trait]
impl moss_platform_jobs::JobHandler for Counter {
    async fn execute_in_data_context(&self, _: Actor, metadata: &Metadata) -> Result<(), Error> {
        self.runs.fetch_add(1, Ordering::SeqCst);
        self.kinds
            .lock()
            .unwrap()
            .push(metadata.job_kind().to_owned());
        Ok(())
    }
}

#[tokio::main]
async fn main() {
    let mode = std::env::args().nth(1).unwrap();
    let kinds: Vec<String> = std::env::var("FIXTURE_KINDS")
        .unwrap()
        .split(',')
        .map(str::to_owned)
        .collect();
    let specs: Vec<QueueSpec> = kinds.iter().map(|k| spec(k)).collect();
    let admin_url = std::env::var("FIXTURE_ADMIN_URL").unwrap();
    let (admin, connection) = tokio_postgres::connect(&admin_url, tokio_postgres::NoTls)
        .await
        .unwrap();
    tokio::spawn(async move {
        let _ = connection.await;
    });
    match mode.as_str() {
        "release" => {
            let queue = Queue::connect(
                &std::env::var("FIXTURE_APP_URL").unwrap(),
                Role::Producer,
                specs.clone(),
            )
            .await
            .unwrap();
            let resolve = |ready: &import::Ready| -> Option<(String, Value)> {
                let spec = specs
                    .iter()
                    .find(|s| Some(&s.name) == queue_name(&ready.rust_kind).as_ref())?;
                Some((
                    spec.name.clone(),
                    json!({"actorUserId": ready.actor_user_id, "moduleId": spec.module_id,
                    "jobKind": spec.name, "manifestHash": HASH}),
                ))
            };
            let out = import::release_ready(&admin, &queue, &resolve, Utc::now())
                .await
                .unwrap();
            println!(
                "{}",
                json!({"enqueued": out.enqueued, "alreadyReleased": out.already_released,
                "unresolved": out.unresolved, "schedules": out.schedules})
            );
        }
        "work" => {
            let queue = Queue::connect(
                &std::env::var("FIXTURE_WORKER_URL").unwrap(),
                Role::Worker,
                specs,
            )
            .await
            .unwrap();
            let handler = Counter {
                runs: AtomicU64::new(0),
                kinds: Mutex::new(vec![]),
            };
            for _ in 0..200 {
                if !queue.run_one(&handler).await.unwrap_or(true) {
                    break;
                }
            }
            println!(
                "{}",
                json!({"runs": handler.runs.load(Ordering::SeqCst), "kinds": *handler.kinds.lock().unwrap()})
            );
        }
        _ => std::process::exit(2),
    }
}
