//! The real service: every action and read goes through `HerdrService` (the v2 `AgentBackend`
//! seam). Plain `/api/health` and CLI tools are used only for the Phase 0 preconditions.

use super::{Svc, Window};
use async_trait::async_trait;
use moss_agent_backend::herdr::actions::{Actions, HttpActions};
use moss_agent_backend::herdr::{HerdrConfig, HerdrService, Token};
use moss_agent_backend::{AgentBackend, BackendError, Chat, ChatKey, OwnerId};
use serde_json::Value;
use std::any::Any;
use std::path::Path;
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
        let http = HttpActions::new(cfg.port, Token::new(token.trim()));
        let service = HerdrService::connect(cfg, super::super::owner()).await?;
        Ok(Live { service, http })
    }
}

/// A connection with `key`'s chat open. The chat stays watched until it is dropped.
async fn watching(key: &ChatKey) -> Result<(HerdrService, Chat), BackendError> {
    let cfg = HerdrConfig::from_herdr_defaults()?;
    let service = HerdrService::connect(cfg, super::super::owner()).await?;
    let chat = service.chat(&super::super::owner(), key).await?;
    Ok((service, chat))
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
    fn backend(&self) -> &dyn AgentBackend {
        &self.service
    }

    fn owner(&self) -> OwnerId {
        super::super::owner()
    }

    /// A new connection each time. A long-lived watch can keep saying "working" after the agent stopped.
    async fn fresh_chat(&self, key: &ChatKey) -> Result<Chat, BackendError> {
        let (_svc, chat) = watching(key).await?;
        Ok(chat)
    }

    async fn health(&self) -> Result<Value, ()> {
        tokio::time::timeout(CALL_LIMIT, self.http.health())
            .await
            .map_err(drop)?
            .map_err(drop)
    }

    async fn kept_in(&self, artifact: &str, folder: &Path) -> Result<bool, ()> {
        let folder = folder.to_str().ok_or(())?;
        let shown = tool("herdr-artifact", &["show", artifact, "--json"]).await?;
        let tasks = tool("herdr-task", &["list", "--json", "--folder", folder]).await?;
        Ok(published_by(&shown, &tasks))
    }

    async fn publish_scratch_artifact(&self, folder: &Path, title: &str) -> Result<String, ()> {
        let folder_str = folder.to_str().ok_or(())?;
        let dir = std::env::temp_dir().join(format!("moss-probe-art-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir_all(&dir).await.map_err(drop)?;
        let recipe = serde_json::json!({
            "recipe": 1,
            "blocks": [{ "type": "text", "md": "Scratch probe artifact." }]
        });
        let write_res = tokio::fs::write(dir.join("recipe.json"), recipe.to_string()).await;
        let dir_str = dir.to_str().ok_or(()).map(str::to_owned);
        let res = match (write_res, dir_str) {
            (Ok(()), Ok(path)) => {
                tool(
                    "herdr-artifact",
                    &[
                        "publish", &path, "--title", title, "--folder", folder_str, "--json",
                    ],
                )
                .await
            }
            _ => Err(()),
        };
        let _ = tokio::fs::remove_dir_all(&dir).await;
        res?["id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .ok_or(())
    }

    async fn watch(&self, key: &str) -> Result<Box<dyn Any + Send>, ()> {
        let (svc, _) = watching(&ChatKey(key.to_string())).await.map_err(drop)?;
        Ok(Box::new(svc))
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
