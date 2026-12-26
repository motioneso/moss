//! Connected-tool routes and the sort worker, served by the host.
//!
//! Sorting and preparation use the model router when the server has one, and report "no model"
//! otherwise.
use std::{
    sync::{atomic::AtomicBool, atomic::Ordering, Arc},
    time::Duration,
};

use async_trait::async_trait;
use axum::Router;
use moss_host_jobs::model_jobs::{Ability, ModelPort};
use moss_integrations::sortmap::SortedBy;
use moss_integrations_host::{
    jobs::{IntegrationJobs, SortJobs},
    manifest::queue_specs,
    mcp::McpDiscoverer,
    ports::{ModelFailure, SortModel},
    prepare_jobs::PrepareJobs,
    routes::{router, Integrations},
};
use moss_platform_jobs::{Queue, Role};
use safety_core::{
    db::{Database, RuntimeRole},
    secret::SecretCipher,
};
use uuid::Uuid;

/// Used when the server has no model router.
struct NoModel;

#[async_trait]
impl SortModel for NoModel {
    async fn select(&self, _: Uuid) -> Option<SortedBy> {
        None
    }
    async fn run(&self, _: Uuid, _: &str, _: u32) -> Result<String, ModelFailure> {
        Err(ModelFailure::NotReady)
    }
}

/// The router-backed model, as the sort and preparation jobs use it.
struct RouterModel(Arc<dyn ModelPort>);

#[async_trait]
impl SortModel for RouterModel {
    async fn select(&self, actor: Uuid) -> Option<SortedBy> {
        let model = self.0.json_model(actor).await?;
        Some(SortedBy {
            model,
            provider: "router".to_owned(),
        })
    }
    async fn run(
        &self,
        actor: Uuid,
        prompt: &str,
        max_output_tokens: u32,
    ) -> Result<String, ModelFailure> {
        match self
            .0
            .generate(actor, Ability::Json, prompt, max_output_tokens)
            .await
        {
            Ok(text) => Ok(text),
            Err(moss_platform_contracts::Error::Unavailable) => Err(ModelFailure::NotReady),
            Err(_) => Err(ModelFailure::Error),
        }
    }
}

pub struct Wiring {
    pub producer_url: String,
    pub worker_url: String,
    pub model: Option<Arc<dyn ModelPort>>,
}

/// Builds the routes and starts the worker loop, which stops when `stop` is set.
pub async fn routes(
    app: Database,
    wiring: Wiring,
    stop: Arc<AtomicBool>,
) -> Result<Router, String> {
    // Same variables as the old server. A missing or refused key leaves the routes answering 503.
    let env: std::collections::HashMap<String, String> = [
        "NODE_ENV",
        "JARVIS_INTEGRATIONS_SECRET_KEY",
        "JARVIS_INTEGRATIONS_SECRET_KEY_ID",
        "JARVIS_INTEGRATIONS_SECRET_KEYS",
    ]
    .into_iter()
    .filter_map(|name| {
        std::env::var(name)
            .ok()
            .map(|value| (name.to_owned(), value))
    })
    .collect();
    let cipher = SecretCipher::integrations(&env).ok().map(Arc::new);
    let producer = Queue::connect(&wiring.producer_url, Role::Producer, queue_specs())
        .await
        .map_err(|_| "integrations queue".to_owned())?;
    let worker = Queue::connect(&wiring.worker_url, Role::Worker, queue_specs())
        .await
        .map_err(|_| "integrations worker queue".to_owned())?;
    let worker_db = Database::connect(&wiring.worker_url, 4, RuntimeRole::Worker).await?;
    let worker_url = wiring.worker_url;
    let model: Arc<dyn SortModel> = match wiring.model {
        Some(port) => Arc::new(RouterModel(port)),
        None => Arc::new(NoModel),
    };
    let producer = Arc::new(producer);
    let sweep_queue = producer.clone();
    let jobs = IntegrationJobs {
        sort: SortJobs {
            db: worker_db.clone(),
            cipher: cipher.clone(),
            model: model.clone(),
            queue: Some(producer.clone()),
        },
        prepare: PrepareJobs {
            db: worker_db,
            cipher: cipher.clone(),
            model: model.clone(),
        },
    };
    tokio::spawn(async move {
        // Tools that were never sorted get a job, in case an earlier one was lost.
        if SortJobs::sweep_at_start(&sweep_queue, &worker_url)
            .await
            .is_err()
        {
            eprintln!("integrations: could not look for unsorted tools at start-up");
        }
        while !stop.load(Ordering::Relaxed) {
            match worker.run_one(&jobs).await {
                Ok(true) => continue,
                _ => tokio::time::sleep(Duration::from_secs(2)).await,
            }
        }
    });
    Ok(router(Arc::new(Integrations {
        db: app,
        cipher,
        discoverer: Arc::new(McpDiscoverer::default()),
        model,
        queue: Some(producer),
    })))
}
