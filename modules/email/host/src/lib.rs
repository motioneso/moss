//! Email host assembly. It answers the package's `email.*` resources with SQL under the
//! signed-in person's row-level security. The package never sees the person, a
//! connection or SQL.
use anyhow::{ensure, Result};
use moss_module_host::runtime::{CallScope, Ports, Request};
use safety_core::db::{DataContext, Database};
use serde_json::Value;
use std::sync::Arc;

pub mod alert;
pub mod package;
pub mod store;
pub mod threads;
pub mod understand;

pub const MODULE_ID: &str = "email";

pub struct EmailPorts {
    database: Database,
    runtime: tokio::runtime::Runtime,
    next: Arc<dyn Ports>,
    alert_notify: Option<Arc<dyn alert::AlertNotifyQueue>>,
}

impl EmailPorts {
    pub fn new(database: Database, next: Arc<dyn Ports>) -> Result<Self> {
        Ok(Self {
            database,
            runtime: tokio::runtime::Runtime::new()?,
            next,
            alert_notify: None,
        })
    }

    pub fn with_alert_notify(mut self, queue: Arc<dyn alert::AlertNotifyQueue>) -> Self {
        self.alert_notify = Some(queue);
        self
    }
}

impl Ports for EmailPorts {
    fn invoke(&self, scope: &CallScope, port: &str, request: &Request) -> Result<Value> {
        if port != "kv" || scope.module().id != MODULE_ID || !request.resource.starts_with("email.")
        {
            return self.next.invoke(scope, port, request);
        }
        moss_module_host::runtime::authorize(scope.module(), port, request)?;
        ensure!(!scope.remaining().is_zero(), "Email deadline expired");
        let (result, posted_message) = self.runtime.block_on(async {
            tokio::time::timeout(scope.remaining(), async {
                let cx =
                    DataContext::open_bounded(&self.database, scope.access(), scope.remaining())
                        .await
                        .map_err(|_| anyhow::anyhow!("Email data unavailable"))?;
                let mut posted_message = None;
                let result = if request.resource == "email.alert-settings" {
                    match request.operation.as_str() {
                        "get" => alert::read_settings(&cx).await?,
                        "set" => alert::write_settings(&cx, &request.parameters).await?,
                        _ => anyhow::bail!("Unknown email resource"),
                    }
                } else if request.resource == "email.chat-alert" && request.operation == "set" {
                    let out =
                        alert::process_alerts(&cx, scope.access().actor_user_id()).await?;
                    posted_message = out.posted_message;
                    out.response
                } else if request.resource.starts_with("email.understand")
                    || request.resource == "email.suppression"
                    || request.resource == "email.triage-feedback"
                {
                    understand::run(&cx, request).await?
                } else if request.resource == "email.thread" || request.resource == "email.recent" {
                    threads::run(&cx, request).await?
                } else {
                    store::run(&cx, request).await?
                };
                cx.commit_bounded(scope.remaining())
                    .await
                    .map_err(|_| anyhow::anyhow!("Email data unavailable"))?;
                Ok::<_, anyhow::Error>((result, posted_message))
            })
            .await
            .map_err(|_| anyhow::anyhow!("Email deadline expired"))?
        })?;
        if let (Some(message_id), Some(queue)) = (posted_message, &self.alert_notify) {
            if let Err(err) = queue.notify(scope.access().actor_user_id(), message_id) {
                eprintln!("moss-email: failed to enqueue chat.email-notify: {err}");
            }
        }
        Ok(result)
    }
    fn finish_call(&self, scope: &CallScope, success: bool) -> Result<()> {
        self.next.finish_call(scope, success)
    }
}
