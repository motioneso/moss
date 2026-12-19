//! Server-held agent backend slot (`Option<Arc<dyn AgentBackend>>`), held inside
//! `ServerModules` beside the IMAP idle manager and shared with the agent routes.
//!
//! When a link already exists at server start, connects in the background (with a brief
//! initial wait so healthy local herdr is ready before the first request) and retries with
//! backoff if herdr is down.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use moss_agent_backend::herdr::{HerdrConfig, HerdrService};
use moss_agent_backend::{AgentBackend, BackendError, Health, OwnerId};
use safety_core::access::AccessContext;
use safety_core::db::{DataContext, Database};
use tokio::sync::RwLock;
use uuid::Uuid;

const STARTUP_CONNECT_WAIT: Duration = Duration::from_secs(2);
const RETRY_INITIAL: Duration = Duration::from_secs(5);
const RETRY_MAX: Duration = Duration::from_secs(30);

/// Factory seam for opening an [`AgentBackend`]. Production uses [`HerdrConnector`]; tests
/// plug in `FakeBackend`.
#[async_trait::async_trait]
pub trait BackendConnector: Send + Sync {
    async fn connect(&self, owner: OwnerId) -> Result<Arc<dyn AgentBackend>, BackendError>;
}

pub struct HerdrConnector;

#[async_trait::async_trait]
impl BackendConnector for HerdrConnector {
    async fn connect(&self, owner: OwnerId) -> Result<Arc<dyn AgentBackend>, BackendError> {
        let cfg = HerdrConfig::from_herdr_defaults()?;
        let svc = HerdrService::connect(cfg, owner).await?;
        Ok(Arc::new(svc))
    }
}

/// Shared holder for the server's single `Option<Arc<dyn AgentBackend>>`.
#[derive(Clone)]
pub struct AgentBackendHolder {
    inner: Arc<RwLock<Option<Arc<dyn AgentBackend>>>>,
    down_since: Arc<Mutex<Option<SystemTime>>>,
    connector: Arc<dyn BackendConnector>,
}

impl AgentBackendHolder {
    pub fn herdr() -> Self {
        Self::with_connector(Arc::new(HerdrConnector))
    }

    pub fn with_connector(connector: Arc<dyn BackendConnector>) -> Self {
        Self {
            inner: Arc::new(RwLock::new(None)),
            down_since: Arc::new(Mutex::new(None)),
            connector,
        }
    }

    /// Returns the currently held backend, if connected.
    pub async fn get(&self) -> Option<Arc<dyn AgentBackend>> {
        self.inner.read().await.clone()
    }

    /// Installs a connected backend into the holder.
    pub async fn set(&self, backend: Arc<dyn AgentBackend>) {
        *self.inner.write().await = Some(backend);
        *self.down_since.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// Connects a new backend for `owner` without installing it yet.
    pub async fn connect_for(&self, owner: OwnerId) -> Result<Arc<dyn AgentBackend>, BackendError> {
        self.connector.connect(owner).await
    }

    /// Reports health when a link record exists in Postgres.
    pub async fn health_when_linked(&self) -> Health {
        if let Some(backend) = self.get().await {
            return backend.health().await;
        }
        let since = self
            .down_since
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .unwrap_or_else(SystemTime::now);
        Health::Down { since }
    }

    /// Reads `app.agent_link_owner()` at startup and connects when a link exists.
    /// Never blocks server startup for long and never crashes startup when herdr is down.
    pub async fn connect_on_startup(&self, database: Database, stop: Arc<AtomicBool>) {
        let owner = match lookup_link_owner(&database).await {
            Ok(Some(owner)) => owner,
            Ok(None) => return,
            Err(()) => {
                safety_core::diag::step("agents", "startup_link_lookup_failed");
                return;
            }
        };

        let first = tokio::time::timeout(
            STARTUP_CONNECT_WAIT,
            self.connector.connect(OwnerId(owner)),
        )
        .await;
        if let Ok(Ok(backend)) = first {
            self.set(backend).await;
            safety_core::diag::step("agents", "connected_at_startup");
            return;
        }

        {
            let mut down = self.down_since.lock().unwrap_or_else(|e| e.into_inner());
            if down.is_none() {
                *down = Some(SystemTime::now());
            }
        }
        safety_core::diag::step("agents", "startup_connect_retrying");

        let holder = self.clone();
        tokio::spawn(async move {
            let mut wait = RETRY_INITIAL;
            while !stop.load(Ordering::Relaxed) {
                tokio::time::sleep(wait).await;
                if stop.load(Ordering::Relaxed) || holder.get().await.is_some() {
                    return;
                }
                let current_owner = match lookup_link_owner(&database).await {
                    Ok(Some(id)) => id,
                    Ok(None) => return,
                    Err(()) => {
                        wait = (wait * 2).min(RETRY_MAX);
                        continue;
                    }
                };
                if let Ok(backend) = holder.connector.connect(OwnerId(current_owner)).await {
                    holder.set(backend).await;
                    safety_core::diag::step("agents", "connected_after_retry");
                    return;
                }
                wait = (wait * 2).min(RETRY_MAX);
            }
        });
    }
}

async fn lookup_link_owner(database: &Database) -> Result<Option<Uuid>, ()> {
    let access = AccessContext::new(Uuid::nil(), "agents:startup");
    let cx = DataContext::open(database, &access).await.map_err(|_| ())?;
    let owner = moss_chat_store::agents::link_owner(cx.db())
        .await
        .map_err(|_| ())?;
    let _ = cx.commit().await;
    Ok(owner)
}
