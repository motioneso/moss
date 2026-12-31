//! The host half of the Moss tool gateway.
//!
//! Each agent loads `moss-tool-gateway` as a tool server. That program holds no tools and no
//! secrets: it connects back here over a private socket, proves itself with the lease it was
//! given, and forwards `list` and `call`. Every call is routed through `approvals::route`, so a
//! write the person has not trusted waits for their answer before it runs.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

use crate::approvals::{route, CallFacts, Risk, Route, ToolFacts};
use crate::driver::Answer;

/// Room for the opening line that carries the lease, and how long a caller has to send it.
const HELLO_BYTES: u64 = 512;
const HELLO_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDef {
    /// Bare name. Agents see it as `mcp__moss__<name>` (Claude, Codex) or `moss_<name>` (OpenCode).
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    pub description: String,
    pub input_schema: Value,
    pub facts: ToolFacts,
}

pub type ToolFuture = Pin<Box<dyn Future<Output = Result<String, String>> + Send>>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedToolCall {
    pub tool_facts: ToolFacts,
    pub call_facts: CallFacts,
    /// Immediate deterministic refusal (e.g. blocked route, unknown route, consent off) returned
    /// directly without raising an approval card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusal: Option<String>,
}

pub type ResolveFuture = Pin<Box<dyn Future<Output = Option<ResolvedToolCall>> + Send>>;

/// Where tools come from. The app supplies these; the gateway only routes.
pub trait ToolHost: Send + Sync + 'static {
    fn tools(&self, account: &str) -> Vec<ToolDef>;
    /// Optional per-call policy resolution from the server (live YOLO, taint, and per-route risk).
    fn resolve(&self, _account: &str, _name: &str, _args: &Value) -> ResolveFuture {
        Box::pin(async { None })
    }
    /// `account` is the account whose gateway accepted the call, so the host can scope it.
    fn call(&self, account: &str, name: &str, args: Value) -> ToolFuture;
}

/// A safe preparation failure is different from a person's refusal.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PreparationError {
    pub code: String,
    pub message: String,
}
pub type Confirmation = Result<Answer, PreparationError>;
pub type ConfirmFuture = Pin<Box<dyn Future<Output = Confirmation> + Send>>;
/// Shows the person an approval card and waits for their answer.
pub type Confirm = Arc<dyn Fn(String, Value) -> ConfirmFuture + Send + Sync>;
/// The live facts for one call: YOLO switch, taint, marks. Read at call time, never cached.
pub type CallFactsFn = Arc<dyn Fn() -> CallFacts + Send + Sync>;

/// What the gateway program sends.
#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
enum GatewayOp {
    Hello { lease: String },
    List,
    Call { name: String, arguments: Value },
}

pub struct GatewayHost {
    pub socket: PathBuf,
    /// Owner-only file holding the lease. Only its path goes into the agent's launch, because
    /// any process of the same OS user can read another's command line.
    pub lease_file: PathBuf,
    task: tokio::task::JoinHandle<()>,
    changed: tokio::sync::watch::Sender<u64>,
}

impl Drop for GatewayHost {
    fn drop(&mut self) {
        self.task.abort();
        if !self
            .socket
            .to_string_lossy()
            .starts_with(crate::ipc::TCP_PREFIX)
        {
            let _ = std::fs::remove_file(&self.socket);
        }
        let _ = std::fs::remove_file(&self.lease_file);
    }
}

impl GatewayHost {
    pub fn tools_changed(&self) {
        self.changed
            .send_modify(|generation| *generation = generation.wrapping_add(1));
    }

    /// Listens on a new owner-only socket in `dir` (or on loopback, see `ipc`) and writes the
    /// lease beside it. `dir` must be the account's own folder, which confinement keeps other
    /// accounts out of. Must run inside the async runtime.
    pub fn start(
        account: &str,
        dir: &Path,
        host: Arc<dyn ToolHost>,
        confirm: Confirm,
        facts: CallFactsFn,
    ) -> std::io::Result<Self> {
        Self::start_on(account, dir, host, confirm, facts, crate::ipc::loopback())
    }

    pub fn start_on(
        account: &str,
        dir: &Path,
        host: Arc<dyn ToolHost>,
        confirm: Confirm,
        facts: CallFactsFn,
        use_loopback: bool,
    ) -> std::io::Result<Self> {
        let lease = crate::hello::random_secret();
        let name = crate::hello::random_secret()[..12].to_string();
        let lease_file = dir.join(format!("gw-{name}.lease"));
        crate::ipc::write_private(&lease_file, &lease)?;
        let bound = crate::ipc::Listener::bind(dir, &format!("gw-{name}"), use_loopback);
        let (listener, address) = match bound {
            Ok(bound) => bound,
            Err(e) => {
                let _ = std::fs::remove_file(&lease_file);
                return Err(e);
            }
        };
        let socket = PathBuf::from(address);
        let expected = lease.clone();
        let account = account.to_string();
        let (changed, _) = tokio::sync::watch::channel(0);
        let notifications = changed.clone();
        let task = tokio::spawn(async move {
            loop {
                // A refused peer or a transient accept error must not end the listener.
                let Ok(stream) = listener.accept().await else {
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                    continue;
                };
                let (host, confirm, facts, expected, account) = (
                    host.clone(),
                    confirm.clone(),
                    facts.clone(),
                    expected.clone(),
                    account.clone(),
                );
                let changes = notifications.subscribe();
                tokio::spawn(async move {
                    let _ =
                        serve_one(stream, &expected, &account, host, confirm, facts, changes).await;
                });
            }
        });
        Ok(Self {
            socket,
            lease_file,
            task,
            changed,
        })
    }
}

async fn serve_one<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(
    stream: S,
    expected: &str,
    account: &str,
    host: Arc<dyn ToolHost>,
    confirm: Confirm,
    facts: CallFactsFn,
    mut changes: tokio::sync::watch::Receiver<u64>,
) -> std::io::Result<()> {
    let (read, mut write) = tokio::io::split(stream);
    let mut read = BufReader::new(read);

    // The first line must be the right lease, or the connection closes with nothing said. Any
    // local program can open a loopback port, so the unproven line is bounded in size and time.
    let mut first = String::new();
    let mut unproven = (&mut read).take(HELLO_BYTES);
    match tokio::time::timeout(HELLO_WAIT, unproven.read_line(&mut first)).await {
        Ok(Ok(n)) if n > 0 => {}
        _ => return Ok(()),
    }
    match serde_json::from_str::<GatewayOp>(&first) {
        Ok(GatewayOp::Hello { lease }) if crate::hello::same_secret(&lease, expected) => {}
        _ => return Ok(()),
    }
    write.write_all(b"{\"ok\":true}\n").await?;
    let mut lines = read.lines();

    let (out_tx, mut out_rx) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
    let mut tasks = tokio::task::JoinSet::new();

    loop {
        tokio::select! {
            line = lines.next_line() => match line? {
                Some(line) => {
                    let request: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
                    let id = request["id"].clone();
                    match serde_json::from_value::<GatewayOp>(request) {
                        Ok(GatewayOp::List) => {
                            let mut reply = json!({"tools": host.tools(account)});
                            reply["id"] = id;
                            let mut out = serde_json::to_vec(&reply).expect("json");
                            out.push(b'\n');
                            write.write_all(&out).await?;
                        }
                        Ok(GatewayOp::Call { name, arguments }) => {
                            let (host, confirm, facts, account, out_tx) = (
                                host.clone(),
                                confirm.clone(),
                                facts.clone(),
                                account.to_string(),
                                out_tx.clone(),
                            );
                            tasks.spawn(async move {
                                let mut reply = call_tool(
                                    &*host,
                                    &confirm,
                                    &facts,
                                    &account,
                                    &name,
                                    arguments,
                                )
                                .await;
                                reply["id"] = id;
                                let mut out = serde_json::to_vec(&reply).expect("json");
                                out.push(b'\n');
                                let _ = out_tx.send(out);
                            });
                        }
                        _ => {
                            let mut reply = json!({"error": "bad request"});
                            reply["id"] = id;
                            let mut out = serde_json::to_vec(&reply).expect("json");
                            out.push(b'\n');
                            write.write_all(&out).await?;
                        }
                    }
                }
                None => break,
            },
            changed = changes.changed() => {
                if changed.is_err() {
                    break;
                }
                write.write_all(b"{\"event\":\"list_changed\"}\n").await?;
            }
            Some(out) = out_rx.recv() => {
                write.write_all(&out).await?;
            }
            Some(_) = tasks.join_next(), if !tasks.is_empty() => {}
        }
    }
    tasks.abort_all();
    Ok(())
}

/// Routes one call. Public so the runner's tests can drive the approval path without an agent.
pub async fn call_tool(
    host: &dyn ToolHost,
    confirm: &Confirm,
    facts: &CallFactsFn,
    account: &str,
    name: &str,
    arguments: Value,
) -> Value {
    let Some(def) = host.tools(account).into_iter().find(|t| t.name == name) else {
        return json!({"isError": true, "text": format!("Moss has no tool called {name}.")});
    };
    let (tool_facts, call_facts) = match host.resolve(account, name, &arguments).await {
        Some(resolved) => {
            if let Some(refusal) = resolved.refusal {
                return json!({"isError": true, "route": Route::AutoRun, "text": refusal});
            }
            (resolved.tool_facts, resolved.call_facts)
        }
        None => (def.facts.clone(), facts()),
    };
    let decision = route(&tool_facts, &call_facts);
    let allowed = match decision {
        Route::AutoRun | Route::YoloRun => true,
        Route::Confirm | Route::YoloConfirm => {
            match confirm(name.to_string(), arguments.clone()).await {
                Ok(answer) => answer == Answer::Allow,
                Err(error) => {
                    return json!({"isError":true,"route":decision,
                    "code":error.code,"text":error.message})
                }
            }
        }
    };
    if !allowed {
        return json!({"isError": true, "route": decision, "text": "The person did not approve this action."});
    }
    // Metadata only. A plain read claims nothing.
    let approval = match decision {
        Route::Confirm | Route::YoloConfirm => Some("approved"),
        Route::YoloRun => Some("policy"),
        Route::AutoRun if tool_facts.risk != Risk::Read => Some("policy"),
        Route::AutoRun => None,
    };
    let (is_error, text) = match host.call(account, name, arguments).await {
        Ok(text) => (false, text),
        Err(text) => (true, text),
    };
    let mut reply = json!({"isError": is_error, "route": decision, "text": text});
    if let Some(approval) = approval {
        reply["approval"] = json!(approval);
    }
    reply
}

/// The text the model reads for a finished call. Prepends one plain line saying how the
/// action was cleared, so the model never tells the person no approval happened.
pub fn model_text(reply: &Value) -> String {
    let text = reply["text"].as_str().unwrap_or("No answer from Moss.");
    let is_error = reply["isError"] != false;
    match reply["approval"].as_str() {
        Some("approved") if !is_error => {
            format!("[Approval: the person approved this action on its card before it ran.]\n{text}")
        }
        Some("approved") => format!(
            "[Approval: the person approved this action on its card, but it then failed.]\n{text}"
        ),
        Some("policy") => format!(
            "[Approval: no card was shown because the person's settings let this action run without one.]\n{text}"
        ),
        _ => text.to_string(),
    }
}

#[cfg(all(test, unix))]
#[path = "gateway_tests.rs"]
mod tests;

#[path = "gateway_content.rs"]
mod content;
pub use content::model_content;
