//! The real service: its socket for snapshot and chats, its HTTP calls for the rest.

use super::{Svc, Window};
use async_trait::async_trait;
use moss_agent_backend::herdr::actions::{Actions, HttpActions};
use moss_agent_backend::herdr::{HerdrConfig, HerdrService, Token};
use moss_agent_backend::{AgentBackend, BackendError, ChatKey};
use serde_json::Value;
use std::sync::Mutex;
use std::time::Duration;

const CALL_LIMIT: Duration = Duration::from_secs(90);

pub struct Live {
    service: HerdrService,
    http: HttpActions,
    watched: Mutex<Vec<String>>,
}

impl Live {
    pub async fn connect() -> Result<Self, BackendError> {
        let cfg = HerdrConfig::from_herdr_defaults()?;
        let token = tokio::fs::read_to_string(&cfg.token_file)
            .await
            .map_err(|_| BackendError::Refused("the service token file cannot be read".into()))?;
        let http = HttpActions { port: cfg.port, token: Token::new(token.trim()) };
        let service = HerdrService::connect(cfg, super::super::owner()).await?;
        Ok(Live { service, http, watched: Mutex::new(vec![]) })
    }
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
        tokio::time::timeout(CALL_LIMIT, self.http.action(body)).await.map_err(drop)?.map_err(drop)
    }

    async fn health(&self) -> Result<Value, ()> {
        tokio::time::timeout(CALL_LIMIT, self.http.health()).await.map_err(drop)?.map_err(drop)
    }

    async fn snapshot(&self) -> Result<Value, ()> {
        self.service.raw_snapshot().ok_or(())
    }

    async fn chat(&self, key: &str) -> Result<Value, ()> {
        let keys = {
            let mut w = self.watched.lock().unwrap();
            if w.iter().any(|k| k == key) {
                None
            } else {
                w.push(key.to_string());
                Some(w.iter().map(|k| ChatKey(k.clone())).collect::<Vec<_>>())
            }
        };
        if let Some(keys) = keys {
            self.service.watch(&super::super::owner(), &keys).await.map_err(drop)?;
        }
        self.service.raw_chat(key).ok_or(())
    }

    async fn get(&self, path: &str) -> Result<(u16, Vec<u8>), ()> {
        tokio::time::timeout(CALL_LIMIT, self.http.get(path)).await.map_err(drop)?.map_err(drop)
    }

    async fn window(&self) -> Window {
        let bin = format!("{}/.local/bin/herdr-app", std::env::var("HOME").unwrap_or_default());
        let out = tokio::process::Command::new(bin).arg("status").kill_on_drop(true).output();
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
        assert_eq!(window_from(Some(2), "herdr-app: no Herdr window at x: refused"), Window::Closed);
        assert_eq!(window_from(Some(2), "something else"), Window::Unknown);
        assert_eq!(window_from(Some(1), "no Herdr window"), Window::Unknown);
        assert_eq!(window_from(None, ""), Window::Unknown);
    }
}
