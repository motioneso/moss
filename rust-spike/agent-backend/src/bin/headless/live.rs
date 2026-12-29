//! The real service: its socket for snapshot and chats, its HTTP calls for the rest.

use super::{Svc, Window};
use async_trait::async_trait;
use moss_agent_backend::herdr::actions::{Actions, HttpActions};
use moss_agent_backend::herdr::snapshot::absolute_folder;
use moss_agent_backend::herdr::{HerdrConfig, HerdrService, Token};
use moss_agent_backend::{AgentBackend, BackendError, ChatKey};
use serde_json::Value;
use std::any::Any;
use std::path::PathBuf;
use std::time::Duration;

const CALL_LIMIT: Duration = Duration::from_secs(90);

pub struct Live {
    service: HerdrService,
    http: HttpActions,
}

impl Live {
    pub async fn connect() -> Result<Self, BackendError> {
        let cfg = HerdrConfig::from_herdr_defaults()?;
        let token = tokio::fs::read_to_string(&cfg.token_file)
            .await
            .map_err(|_| BackendError::Refused("the service token file cannot be read".into()))?;
        let http = HttpActions {
            port: cfg.port,
            token: Token::new(token.trim()),
        };
        let service = HerdrService::connect(cfg, super::super::owner()).await?;
        Ok(Live { service, http })
    }
}

/// A connection with `key`'s chat open. The chat stays watched until it is dropped.
async fn watching(key: &str) -> Result<HerdrService, ()> {
    let cfg = HerdrConfig::from_herdr_defaults().map_err(drop)?;
    let service = HerdrService::connect(cfg, super::super::owner())
        .await
        .map_err(drop)?;
    service
        .chat(&super::super::owner(), &ChatKey(key.to_string()))
        .await
        .map_err(drop)?;
    Ok(service)
}

/// The JSON one of the person's own command-line tools prints.
async fn tool(name: &str, args: &[&str]) -> Result<Value, ()> {
    let bin = format!(
        "{}/.local/bin/{name}",
        std::env::var("HOME").unwrap_or_default()
    );
    let out = tokio::process::Command::new(bin)
        .args(args)
        .kill_on_drop(true)
        .output();
    let out = tokio::time::timeout(CALL_LIMIT, out)
        .await
        .map_err(drop)?
        .map_err(drop)?;
    if !out.status.success() {
        return Err(());
    }
    serde_json::from_slice(&out.stdout).map_err(drop)
}

/// Whether the artifact's publisher is one of the listed tasks' agents.
pub(super) fn published_by(artifact: &Value, tasks: &Value) -> bool {
    let Some(publisher) = artifact["publisher"].as_str().filter(|p| !p.is_empty()) else {
        return false;
    };
    let agents = |t: &'_ Value| {
        t["agents"]
            .as_array()
            .is_some_and(|a| a.iter().any(|a| a["address"] == publisher))
    };
    tasks["tasks"]
        .as_array()
        .is_some_and(|t| t.iter().any(agents))
}

/// Only the "no window" failure counts as closed.
fn window_from(code: Option<i32>, stderr: &str) -> Window {
    match code {
        Some(0) => Window::Open,
        Some(2) if stderr.contains("no Herdr window") => Window::Closed,
        _ => Window::Unknown,
    }
}

#[async_trait]
impl Svc for Live {
    async fn action(&self, body: Value) -> Result<Value, ()> {
        tokio::time::timeout(CALL_LIMIT, self.http.action(body))
            .await
            .map_err(drop)?
            .map_err(drop)
    }

    async fn health(&self) -> Result<Value, ()> {
        tokio::time::timeout(CALL_LIMIT, self.http.health())
            .await
            .map_err(drop)?
            .map_err(drop)
    }

    async fn snapshot(&self) -> Result<Value, ()> {
        self.service.raw_snapshot().ok_or(())
    }

    /// A new connection each time. A long-lived watch can keep saying "working" after the agent stopped.
    async fn chat(&self, key: &str) -> Result<Value, ()> {
        watching(key).await?.raw_chat(key).ok_or(())
    }

    async fn kept_in(&self, artifact: &str, folder: &str) -> Result<bool, ()> {
        let home = std::env::var_os("HOME").map(PathBuf::from).ok_or(())?;
        let folder = absolute_folder(folder, &home).ok_or(())?;
        let folder = folder.to_str().ok_or(())?;
        let shown = tool("herdr-artifact", &["show", artifact, "--json"]).await?;
        let tasks = tool("herdr-task", &["list", "--json", "--folder", folder]).await?;
        Ok(published_by(&shown, &tasks))
    }

    async fn watch(&self, key: &str) -> Result<Box<dyn Any + Send>, ()> {
        Ok(Box::new(watching(key).await?))
    }

    async fn get(&self, path: &str) -> Result<(u16, Vec<u8>), ()> {
        tokio::time::timeout(CALL_LIMIT, self.http.get(path))
            .await
            .map_err(drop)?
            .map_err(drop)
    }

    async fn window(&self) -> Window {
        let bin = format!(
            "{}/.local/bin/herdr-app",
            std::env::var("HOME").unwrap_or_default()
        );
        let out = tokio::process::Command::new(bin)
            .arg("status")
            .kill_on_drop(true)
            .output();
        match tokio::time::timeout(CALL_LIMIT, out).await {
            Ok(Ok(o)) => window_from(o.status.code(), &String::from_utf8_lossy(&o.stderr)),
            _ => Window::Unknown,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_no_window_failure_reads_as_closed() {
        assert_eq!(window_from(Some(0), ""), Window::Open);
        assert_eq!(
            window_from(Some(2), "herdr-app: no Herdr window at x: refused"),
            Window::Closed
        );
        assert_eq!(window_from(Some(2), "something else"), Window::Unknown);
        assert_eq!(window_from(Some(1), "no Herdr window"), Window::Unknown);
        assert_eq!(window_from(None, ""), Window::Unknown);
    }
}
