//! MCP over stdio, multiplexed with runner replies and list-change pushes.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};

use serde_json::{json, Value};

type Output = Arc<Mutex<Box<dyn Write + Send>>>;
type Pending = Arc<Mutex<Waiters>>;

enum Waiter {
    Sync(mpsc::Sender<Value>),
    ToolCall { rpc_id: Value, tool_name: String },
}

#[derive(Default)]
struct Waiters {
    replies: HashMap<u64, Waiter>,
    closed: bool,
}

impl Waiters {
    fn register(&mut self, id: u64, tx: mpsc::Sender<Value>) -> Result<(), ()> {
        self.register_waiter(id, Waiter::Sync(tx))
    }

    fn register_waiter(&mut self, id: u64, waiter: Waiter) -> Result<(), ()> {
        if self.closed {
            return Err(());
        }
        self.replies.insert(id, waiter);
        Ok(())
    }
}

fn tool_call_result(reply: &Value, tool_name: &str) -> Value {
    json!({
        "content": moss_agents::gateway::model_content(reply, tool_name),
        "isError": reply["isError"] != false,
    })
}

fn main() {
    let socket =
        std::env::var("MOSS_TOOL_SOCKET").unwrap_or_else(|_| die("MOSS_TOOL_SOCKET is not set"));
    let lease_file = std::env::var("MOSS_TOOL_LEASE_FILE")
        .unwrap_or_else(|_| die("MOSS_TOOL_LEASE_FILE is not set"));
    let lease = std::fs::read_to_string(&lease_file)
        .unwrap_or_else(|e| die(&format!("cannot read the lease: {e}")));
    let output: Output = Arc::new(Mutex::new(Box::new(std::io::stdout())));
    let initialized = Arc::new(AtomicBool::new(false));
    let mut host = Host::connect(&socket, lease.trim(), output.clone(), initialized.clone());
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let Some(id) = msg.get("id").cloned() else {
            continue;
        };
        let method = msg["method"].as_str().unwrap_or_default();
        let result = match method {
            "initialize" => json!({
                "protocolVersion": msg["params"]["protocolVersion"].as_str().unwrap_or("2025-06-18"),
                "capabilities": {"tools": {"listChanged": true}},
                "serverInfo": {"name": "moss", "version": env!("CARGO_PKG_VERSION")},
            }),
            "ping" => json!({}),
            "tools/list" => {
                let listed = host.ask(json!({"op": "list"}));
                let tools: Vec<Value> = listed["tools"].as_array().into_iter().flatten()
                    .map(|t| json!({"name": t["name"], "description": t["description"], "inputSchema": t["input_schema"]}))
                    .collect();
                json!({"tools": tools})
            }
            "tools/call" => {
                let tool_name = msg["params"]["name"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                host.call_async(
                    id,
                    tool_name,
                    json!({
                        "op": "call", "name": msg["params"]["name"],
                        "arguments": msg["params"].get("arguments").cloned().unwrap_or(json!({})),
                    }),
                );
                continue;
            }
            _ => {
                send(
                    &output,
                    &json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "method not found"}}),
                );
                continue;
            }
        };
        // Holding the output lock also orders initialize before any notification.
        let mut out = output.lock().unwrap();
        write_line(
            &mut **out,
            &json!({"jsonrpc": "2.0", "id": id, "result": result}),
        )
        .unwrap_or_else(|_| die("stdout closed"));
        if method == "initialize" {
            initialized.store(true, Ordering::Release);
        }
    }
}

fn write_line(out: &mut dyn Write, value: &Value) -> std::io::Result<()> {
    serde_json::to_writer(&mut *out, value)?;
    out.write_all(b"\n")?;
    out.flush()
}

fn send(output: &Output, value: &Value) {
    write_line(&mut **output.lock().unwrap(), value).unwrap_or_else(|_| die("stdout closed"));
}

/// One reader owns the socket. Only matching ids can settle a waiting request.
fn read_replies(
    reader: impl BufRead,
    pending: Pending,
    output: Output,
    initialized: Arc<AtomicBool>,
) {
    for line in reader.lines() {
        let Ok(line) = line else { break };
        let Ok(reply) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if let Some(id) = reply["id"].as_u64() {
            let waiter = pending.lock().unwrap().replies.remove(&id);
            match waiter {
                Some(Waiter::Sync(tx)) => {
                    let _ = tx.send(reply);
                }
                Some(Waiter::ToolCall { rpc_id, tool_name }) => {
                    let result = tool_call_result(&reply, &tool_name);
                    let mut out = output.lock().unwrap();
                    if write_line(
                        &mut **out,
                        &json!({"jsonrpc": "2.0", "id": rpc_id, "result": result}),
                    )
                    .is_err()
                    {
                        break;
                    }
                }
                None => {}
            }
        } else if reply["event"] == "list_changed" {
            let mut out = output.lock().unwrap();
            if initialized.load(Ordering::Acquire)
                && write_line(
                    &mut **out,
                    &json!({"jsonrpc":"2.0", "method":"notifications/tools/list_changed"}),
                )
                .is_err()
            {
                break;
            }
        }
    }
    // Dropping the senders wakes every sync waiter on disconnect; fail any in-flight tool calls
    // explicitly so an agent never hangs waiting for a reply that cannot arrive.
    let dropped: Vec<Value> = {
        let mut pending = pending.lock().unwrap();
        pending.closed = true;
        pending
            .replies
            .drain()
            .filter_map(|(_, waiter)| match waiter {
                Waiter::ToolCall { rpc_id, .. } => Some(rpc_id),
                Waiter::Sync(_) => None,
            })
            .collect()
    };
    if !dropped.is_empty() {
        let mut out = output.lock().unwrap();
        for rpc_id in dropped {
            let _ = write_line(
                &mut **out,
                &json!({
                    "jsonrpc": "2.0",
                    "id": rpc_id,
                    "result": {
                        "content": [{"type": "text", "text": "Lost the connection to Moss."}],
                        "isError": true,
                    }
                }),
            );
        }
    }
}

struct Host {
    writer: moss_agents::ipc::StdStream,
    pending: Pending,
    next: AtomicU64,
}

impl Host {
    fn connect(socket: &str, lease: &str, output: Output, initialized: Arc<AtomicBool>) -> Self {
        let mut stream = moss_agents::ipc::StdStream::connect(socket)
            .unwrap_or_else(|e| die(&format!("cannot reach Moss: {e}")));
        write_line(&mut stream, &json!({"op":"hello", "lease":lease}))
            .unwrap_or_else(|_| die("Moss disconnected"));
        let mut reader = BufReader::new(stream.try_clone().expect("clone socket"));
        let mut hello = String::new();
        reader
            .read_line(&mut hello)
            .unwrap_or_else(|_| die("Moss disconnected"));
        if serde_json::from_str::<Value>(&hello).unwrap_or(Value::Null)["ok"] != true {
            die("Moss refused this tool server");
        }
        let pending = Pending::default();
        let waiters = pending.clone();
        std::thread::spawn(move || read_replies(reader, waiters, output, initialized));
        Self {
            writer: stream,
            pending,
            next: AtomicU64::new(1),
        }
    }

    fn ask(&mut self, mut value: Value) -> Value {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        value["id"] = json!(id);
        let (tx, rx) = mpsc::channel();
        self.pending
            .lock()
            .unwrap()
            .register(id, tx)
            .unwrap_or_else(|_| die("lost the connection to Moss"));
        if write_line(&mut self.writer, &value).is_err() {
            die("lost the connection to Moss");
        }
        rx.recv()
            .unwrap_or_else(|_| die("lost the connection to Moss"))
    }

    /// Sends a `tools/call` without blocking stdin, so parallel tool calls from an agent reach
    /// Moss together instead of queueing behind the first approval card.
    fn call_async(&mut self, rpc_id: Value, tool_name: String, mut value: Value) {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        value["id"] = json!(id);
        self.pending
            .lock()
            .unwrap()
            .register_waiter(id, Waiter::ToolCall { rpc_id, tool_name })
            .unwrap_or_else(|_| die("lost the connection to Moss"));
        if write_line(&mut self.writer, &value).is_err() {
            die("lost the connection to Moss");
        }
    }
}

fn die(msg: &str) -> ! {
    eprintln!("moss-tool-gateway: {msg}");
    std::process::exit(1);
}

#[cfg(test)]
#[path = "../gateway_reader_tests.rs"]
mod tests;
