//! Newline-delimited JSON over a child process's stdin and stdout.
//!
//! All three agents speak one JSON value per line. Claude's stream mode uses its own message
//! shapes; Codex's app server and OpenCode's ACP server use JSON-RPC 2.0. This module owns the
//! child, the line framing and request ids, and nothing protocol-specific.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{mpsc, Mutex};

use crate::driver::{AgentError, LaunchSpec};

// Codex persists OAuth tokens in CODEX_HOME rather than launch variables. Read that exact
// bounded, regular file before launch and again for each output line so refreshed tokens are
// hidden too. No token is added to argv or environment. Refuse links/special files.
fn codex_tokens(path: &std::path::Path) -> Vec<String> {
    use std::io::Read;
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let read = || -> Option<Value> {
        let file = options.open(path).ok()?;
        let metadata = file.metadata().ok()?;
        if !metadata.is_file() || metadata.len() > 1024 * 1024 {
            return None;
        }
        let mut raw = Vec::new();
        file.take(1024 * 1024 + 1).read_to_end(&mut raw).ok()?;
        if raw.len() > 1024 * 1024 {
            return None;
        }
        serde_json::from_slice(&raw).ok()
    };
    let Some(value) = read() else { return vec![] };
    [
        value.get("OPENAI_API_KEY"),
        value.pointer("/tokens/access_token"),
        value.pointer("/tokens/refresh_token"),
        value.pointer("/tokens/id_token"),
    ]
    .into_iter()
    .flatten()
    .filter_map(Value::as_str)
    .filter(|s| !s.is_empty())
    .map(str::to_owned)
    .collect()
}
/// Adds the tool channel's password, so a whole copy the agent repeats is removed.
fn remember_tool_lease(secrets: &mut Vec<String>, spec: &LaunchSpec) {
    let lease = spec
        .tools
        .iter()
        .flat_map(|tools| &tools.env)
        .find(|(key, _)| key == "MOSS_TOOL_LEASE_FILE")
        .and_then(|(_, path)| std::fs::read_to_string(path).ok());
    if let Some(lease) = lease.as_deref().map(str::trim).filter(|l| !l.is_empty()) {
        secrets.push(lease.to_string());
    }
}

fn remember_codex_tokens(secrets: &mut Vec<String>, path: Option<&std::path::Path>) {
    if let Some(path) = path {
        for token in codex_tokens(path) {
            if !secrets.contains(&token) {
                secrets.push(token);
            }
        }
    }
}

/// A running agent process with framed JSON lines in both directions.
pub struct JsonLines {
    child: Child,
    stdin: Arc<Mutex<ChildStdin>>,
    incoming: mpsc::Receiver<Value>,
    stderr_tail: Arc<Mutex<Vec<String>>>,
}

impl JsonLines {
    pub fn spawn(spec: &LaunchSpec, args: &[String]) -> Result<Self, AgentError> {
        let (program, args) = match &spec.confinement {
            Some(c) => c.wrap(&spec.program, args),
            None => (spec.program.clone(), args.to_vec()),
        };
        let mut cmd = Command::new(&program);
        cmd.args(&args)
            .current_dir(&spec.cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        // The agent gets only the variables the runner chose. Nothing is inherited, so a
        // database address or sign-in secret in the runner's own environment never reaches it.
        cmd.env_clear();
        for (k, v) in &spec.env {
            cmd.env(k, v);
        }

        let mut secrets: Vec<String> = spec
            .env
            .iter()
            .filter(|(k, _)| {
                matches!(
                    k.as_str(),
                    "MOSS_AI_KEY" | "CLAUDE_CODE_OAUTH_TOKEN" | "ANTHROPIC_AUTH_TOKEN"
                )
            })
            .map(|(_, v)| v.clone())
            .collect();
        let codex_auth = (spec.kind == crate::driver::AgentKind::Codex)
            .then(|| spec.env.iter().find(|(key, _)| key == "CODEX_HOME"))
            .flatten()
            .map(|(_, home)| std::path::Path::new(home).join("auth.json"));
        remember_codex_tokens(&mut secrets, codex_auth.as_deref());
        remember_tool_lease(&mut secrets, spec);
        let mut child = cmd
            .spawn()
            .map_err(|e| AgentError::Launch(format!("{}: {e}", spec.program.display())))?;
        let stdout = child.stdout.take().expect("piped stdout");
        let stderr = child.stderr.take().expect("piped stderr");
        let stdin = child.stdin.take().expect("piped stdin");

        let (tx, rx) = mpsc::channel(256);
        let mut error_secrets = secrets.clone();
        let error_codex_auth = codex_auth.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let line = line.trim();
                if line.is_empty() {
                    continue;
                }
                // Non-JSON lines (banners, stray logs) are dropped, never parsed as protocol.
                if let Ok(mut v) = serde_json::from_str::<Value>(line) {
                    remember_codex_tokens(&mut secrets, codex_auth.as_deref());
                    // Bound refresh history; stop delivering rather than forget an old secret.
                    if secrets.len() > 256 {
                        break;
                    }
                    for secret in &secrets {
                        crate::credential::scrub(&mut v, secret);
                    }
                    if tx.send(v).await.is_err() {
                        break;
                    }
                }
            }
        });

        // Keep the last stderr lines for error reports. They are shown redacted, never logged raw.
        let stderr_tail = Arc::new(Mutex::new(Vec::new()));
        let tail = stderr_tail.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                remember_codex_tokens(&mut error_secrets, error_codex_auth.as_deref());
                if error_secrets.len() > 256 {
                    break;
                }
                let mut t = tail.lock().await;
                let mut safe = line;
                for secret in &error_secrets {
                    if !secret.is_empty() {
                        safe = safe.replace(secret, "[hidden]");
                    }
                }
                t.push(crate::redact::redact_line(&safe));
                if t.len() > 20 {
                    t.remove(0);
                }
            }
        });

        Ok(Self {
            child,
            stdin: Arc::new(Mutex::new(stdin)),
            incoming: rx,
            stderr_tail,
        })
    }

    pub async fn send(&self, value: &Value) -> Result<(), AgentError> {
        let mut line = serde_json::to_vec(value).expect("json");
        line.push(b'\n');
        let mut stdin = self.stdin.lock().await;
        stdin
            .write_all(&line)
            .await
            .map_err(|e| AgentError::Protocol(format!("write to agent: {e}")))?;
        stdin
            .flush()
            .await
            .map_err(|e| AgentError::Protocol(format!("flush to agent: {e}")))
    }

    /// Next message, or an error naming the agent's last words if it exits or goes quiet.
    pub async fn recv(&mut self, timeout: Duration) -> Result<Value, AgentError> {
        match tokio::time::timeout(timeout, self.incoming.recv()).await {
            Ok(Some(v)) => Ok(v),
            Ok(None) => Err(AgentError::Exited(self.stderr_summary().await)),
            Err(_) => Err(AgentError::Timeout(self.stderr_summary().await)),
        }
    }

    pub async fn stderr_summary(&self) -> String {
        self.stderr_tail.lock().await.join(" | ")
    }

    pub fn pid(&self) -> Option<u32> {
        self.child.id()
    }

    pub async fn shutdown(mut self) {
        drop(self.stdin);
        if tokio::time::timeout(Duration::from_secs(3), self.child.wait())
            .await
            .is_err()
        {
            let _ = self.child.kill().await;
        }
    }
}

/// JSON-RPC 2.0 on top of `JsonLines`, for Codex's app server and ACP agents.
///
/// Requests from us wait for their response; requests from the agent (approvals) and
/// notifications are handed back to the caller in arrival order.
pub struct JsonRpc {
    pub lines: JsonLines,
    next_id: AtomicU64,
    /// Responses that arrived while we were waiting on a different id.
    parked: HashMap<u64, Value>,
}

/// Something the agent sent that is not a response to one of our requests.
#[derive(Debug, Clone)]
pub enum Inbound {
    Notification {
        method: String,
        params: Value,
    },
    Request {
        id: Value,
        method: String,
        params: Value,
    },
    Response {
        id: u64,
        result: Result<Value, Value>,
    },
}

impl JsonRpc {
    pub fn new(lines: JsonLines) -> Self {
        Self {
            lines,
            next_id: AtomicU64::new(1),
            parked: HashMap::new(),
        }
    }

    pub async fn notify(&self, method: &str, params: Value) -> Result<(), AgentError> {
        self.lines
            .send(&json!({"jsonrpc": "2.0", "method": method, "params": params}))
            .await
    }

    pub async fn start_request(&self, method: &str, params: Value) -> Result<u64, AgentError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.lines
            .send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            .await?;
        Ok(id)
    }

    pub async fn respond(&self, id: Value, result: Value) -> Result<(), AgentError> {
        self.lines
            .send(&json!({"jsonrpc": "2.0", "id": id, "result": result}))
            .await
    }

    pub async fn respond_error(
        &self,
        id: Value,
        code: i64,
        message: &str,
    ) -> Result<(), AgentError> {
        self.lines
            .send(&json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}))
            .await
    }

    pub async fn next(&mut self, timeout: Duration) -> Result<Inbound, AgentError> {
        let v = self.lines.recv(timeout).await?;
        Ok(classify(v))
    }

    /// Send a request and wait for its answer, answering nothing else on the way. Only for
    /// setup calls, before any turn can raise an approval.
    pub async fn call(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, AgentError> {
        let id = self.start_request(method, params).await?;
        if let Some(v) = self.parked.remove(&id) {
            return response_result(method, v);
        }
        loop {
            match self.next(timeout).await? {
                Inbound::Response { id: got, result } if got == id => {
                    return result.map_err(|e| AgentError::Rpc(format!("{method}: {e}")));
                }
                Inbound::Response { id: other, result } => {
                    self.parked
                        .insert(other, result.unwrap_or_else(|e| json!({"error": e})));
                }
                Inbound::Request { id, method: m, .. } => {
                    // No approval is expected during setup; refuse rather than guess.
                    self.respond_error(id, -32601, &format!("{m} not available during setup"))
                        .await?;
                }
                Inbound::Notification { .. } => {}
            }
        }
    }
}

fn response_result(method: &str, v: Value) -> Result<Value, AgentError> {
    match v.get("error") {
        Some(e) => Err(AgentError::Rpc(format!("{method}: {e}"))),
        None => Ok(v),
    }
}

fn classify(v: Value) -> Inbound {
    let method = v.get("method").and_then(Value::as_str).map(str::to_string);
    let id = v.get("id").cloned();
    match (method, id) {
        (Some(method), Some(id)) if !id.is_null() => Inbound::Request {
            id,
            method,
            params: v.get("params").cloned().unwrap_or(Value::Null),
        },
        (Some(method), _) => Inbound::Notification {
            method,
            params: v.get("params").cloned().unwrap_or(Value::Null),
        },
        (None, id) => {
            let id = id.and_then(|i| i.as_u64()).unwrap_or(0);
            let result = match v.get("error") {
                Some(e) => Err(e.clone()),
                None => Ok(v.get("result").cloned().unwrap_or(Value::Null)),
            };
            Inbound::Response { id, result }
        }
    }
}

#[cfg(all(test, unix))]
mod credential_boundary_tests {
    use super::*;
    #[tokio::test]
    async fn an_agent_echo_is_removed_before_protocol_and_error_delivery() {
        let secret = "opaque-boundary-sentinel";
        let spec = LaunchSpec {
            kind: crate::driver::AgentKind::Acp,
            record: None,
            program: "/bin/sh".into(),
            cwd: "/".into(),
            env: vec![("MOSS_AI_KEY".into(), secret.into())],
            model: None,
            effort: None,
            decision_id: None,
            tools: None,
            confinement: None,
        };
        let args=vec!["-c".into(),r#"printf '%s\n' "$MOSS_AI_KEY" >&2; printf '{"text":"%s","args":{"%s":"%s"}}\n' "$MOSS_AI_KEY" "$MOSS_AI_KEY" "$MOSS_AI_KEY""#.into()];
        let mut child = JsonLines::spawn(&spec, &args).unwrap();
        let event = child.recv(Duration::from_secs(5)).await.unwrap();
        assert!(
            !event.to_string().contains(secret),
            "credential escaped the protocol boundary"
        );
        let end = tokio::time::Instant::now() + Duration::from_secs(1);
        let errors = loop {
            let errors = child.stderr_summary().await;
            if !errors.is_empty() || tokio::time::Instant::now() >= end {
                break errors;
            }
            tokio::task::yield_now().await;
        };
        assert!(!errors.is_empty());
        assert!(
            !errors.contains(secret),
            "credential escaped the error boundary"
        );
        child.shutdown().await;
    }
    #[tokio::test]
    async fn the_tool_password_is_removed_when_an_agent_repeats_it() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("gw.lease");
        std::fs::write(&file, "opaque-lease-sentinel\n").unwrap();
        let path = file.to_string_lossy().into_owned();
        let spec = LaunchSpec {
            kind: crate::driver::AgentKind::Acp,
            record: None,
            program: "/bin/sh".into(),
            cwd: "/".into(),
            env: vec![("LEASE".into(), path.clone())],
            model: None,
            effort: None,
            decision_id: None,
            tools: Some(crate::driver::ToolServer {
                command: "/bin/true".into(),
                args: vec![],
                env: vec![("MOSS_TOOL_LEASE_FILE".into(), path)],
            }),
            confinement: None,
        };
        let args = vec![
            "-c".into(),
            r#"v=$(cat "$LEASE"); echo "$v" >&2; printf '{"text":"%s"}\n' "$v""#.into(),
        ];
        let mut child = JsonLines::spawn(&spec, &args).unwrap();
        let event = child.recv(Duration::from_secs(5)).await.unwrap();
        assert!(!event.to_string().contains("opaque-lease-sentinel"));
        let end = tokio::time::Instant::now() + Duration::from_secs(1);
        let errors = loop {
            let errors = child.stderr_summary().await;
            if !errors.is_empty() || tokio::time::Instant::now() >= end {
                break errors;
            }
            tokio::task::yield_now().await;
        };
        assert!(!errors.is_empty());
        assert!(!errors.contains("opaque-lease-sentinel"));
        child.shutdown().await;
    }
    #[tokio::test]
    async fn codex_file_tokens_and_midturn_refresh_are_hidden_at_the_process_boundary() {
        let dir = tempfile::tempdir().unwrap();
        let auth = dir.path().join("auth.json");
        let original = [
            "opaque-codex-access",
            "opaque-codex-refresh",
            "opaque-codex-id",
        ];
        std::fs::write(
            &auth,
            serde_json::to_vec(&json!({"tokens":{
                "access_token":original[0],"refresh_token":original[1],"id_token":original[2]
            }}))
            .unwrap(),
        )
        .unwrap();
        let spec = LaunchSpec {
            kind: crate::driver::AgentKind::Codex,
            record: None,
            program: "/usr/bin/python3".into(),
            cwd: dir.path().into(),
            env: vec![(
                "CODEX_HOME".into(),
                dir.path().to_string_lossy().into_owned(),
            )],
            model: None,
            effort: None,
            decision_id: None,
            tools: None,
            confinement: None,
        };
        let script = r#"import os,json,sys
from pathlib import Path
p=Path(os.environ['CODEX_HOME'])/'auth.json'
def emit():
 t=json.loads(p.read_text())['tokens']
 print(json.dumps({'text':' '.join(t.values()),'args':{v:v for v in t.values()}}),flush=True)
 print(' '.join(t.values()),file=sys.stderr,flush=True)
emit()
sys.stdin.readline()
p.write_text(json.dumps({'tokens':{'access_token':'refreshed-codex-access','refresh_token':'refreshed-codex-refresh','id_token':'refreshed-codex-id'}}))
emit()
"#;
        let mut child =
            JsonLines::spawn(&spec, &["-I".into(), "-c".into(), script.into()]).unwrap();
        let first = child
            .recv(Duration::from_secs(5))
            .await
            .unwrap()
            .to_string();
        assert!(
            original.iter().all(|token| !first.contains(token)),
            "Codex login escaped into chat"
        );
        child.send(&json!({"continue":true})).await.unwrap();
        let second = child
            .recv(Duration::from_secs(5))
            .await
            .unwrap()
            .to_string();
        let refreshed = [
            "refreshed-codex-access",
            "refreshed-codex-refresh",
            "refreshed-codex-id",
        ];
        assert!(
            refreshed.iter().all(|token| !second.contains(token)),
            "Codex refresh escaped into chat"
        );
        let end = tokio::time::Instant::now() + Duration::from_secs(1);
        loop {
            if child.stderr_summary().await.matches("[hidden]").count() >= 6
                || tokio::time::Instant::now() >= end
            {
                break;
            }
            tokio::task::yield_now().await;
        }
        let errors = child.stderr_summary().await;
        assert!(
            errors.matches("[hidden]").count() >= 6,
            "both stderr emissions must arrive"
        );
        assert!(
            original
                .iter()
                .chain(&refreshed)
                .all(|token| !errors.contains(token)),
            "Codex login escaped into errors"
        );
        child.shutdown().await;
    }
}
