//! The service's plain HTTP calls (health, send, accept) over a local socket.

use super::Token;
use crate::BackendError;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[async_trait::async_trait]
pub trait Actions: Send + Sync {
    async fn action(&self, body: Value) -> Result<Value, BackendError>;
    async fn health(&self) -> Result<Value, BackendError>;
}

#[derive(Debug)]
pub struct HttpActions {
    pub port: u16,
    pub token: Token,
}

fn dechunk(mut b: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    loop {
        let Some(i) = b.windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let n = usize::from_str_radix(String::from_utf8_lossy(&b[..i]).trim(), 16).unwrap_or(0);
        if n == 0 || b.len() < i + 2 + n {
            break;
        }
        out.extend_from_slice(&b[i + 2..i + 2 + n]);
        b = &b[(i + 2 + n + 2).min(b.len())..];
    }
    out
}

impl HttpActions {
    /// A plain GET of one of the service's own paths.
    pub async fn get(&self, path: &str) -> Result<(u16, Vec<u8>), BackendError> {
        self.call("GET", path, None).await
    }

    async fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<(u16, Vec<u8>), BackendError> {
        let mut s = tokio::net::TcpStream::connect(("127.0.0.1", self.port))
            .await
            .map_err(|_| BackendError::Down)?;
        let payload = body.map(|b| b.to_string()).unwrap_or_default();
        let req = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            self.port,
            self.token.expose(),
            payload.len()
        );
        s.write_all(req.as_bytes())
            .await
            .map_err(|_| BackendError::Down)?;
        let mut buf = vec![];
        s.read_to_end(&mut buf)
            .await
            .map_err(|_| BackendError::Down)?;
        let split = buf
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .ok_or(BackendError::Down)?;
        let head = String::from_utf8_lossy(&buf[..split]).to_lowercase();
        let code: u16 = head
            .split_whitespace()
            .nth(1)
            .and_then(|c| c.parse().ok())
            .ok_or(BackendError::Down)?;
        let rest = &buf[split + 4..];
        let body = if head.contains("transfer-encoding: chunked") {
            dechunk(rest)
        } else {
            rest.to_vec()
        };
        Ok((code, body))
    }
}

#[async_trait::async_trait]
impl Actions for HttpActions {
    async fn action(&self, body: Value) -> Result<Value, BackendError> {
        let (code, out) = self.call("POST", "/api/action", Some(&body)).await?;
        let v: Value = serde_json::from_slice(&out).unwrap_or(Value::Null);
        if !(200..300).contains(&code) {
            let why = v
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("the service refused it");
            return Err(BackendError::Refused(why.to_string()));
        }
        if let Some(e) = v.get("error").and_then(Value::as_str) {
            return Err(BackendError::Refused(e.to_string()));
        }
        Ok(v)
    }

    async fn health(&self) -> Result<Value, BackendError> {
        let (code, out) = self.call("GET", "/api/health", None).await?;
        if code != 200 {
            return Err(BackendError::Down);
        }
        serde_json::from_slice(&out).map_err(|_| BackendError::Down)
    }
}
