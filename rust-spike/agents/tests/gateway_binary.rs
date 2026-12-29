//! Runs the real `moss-tool-gateway` program against a loopback gateway and speaks MCP to it over
//! stdio, the way an agent does. It builds and runs on Windows too.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::Arc;

use moss_agents::builtins::BuiltinTools;
use moss_agents::driver::Answer;
use moss_agents::gateway::{Confirm, GatewayHost};
use moss_agents::runner::plain_facts;
use serde_json::{json, Value};

type Waiters = Arc<std::sync::Mutex<Vec<(u64, tokio::sync::oneshot::Sender<Answer>)>>>;

fn deny() -> Confirm {
    Arc::new(|_, _| Box::pin(async { Ok(Answer::Deny) }))
}

fn ask(stdin: &mut impl Write, out: &mut impl BufRead, msg: Value) -> Value {
    writeln!(stdin, "{msg}").unwrap();
    stdin.flush().unwrap();
    let mut line = String::new();
    out.read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap_or_else(|e| panic!("gateway said {line:?}: {e}"))
}

#[tokio::test(flavor = "multi_thread")]
async fn the_gateway_program_answers_initialize_and_lists_tools_over_loopback() {
    let dir = tempfile::tempdir().unwrap();
    let gateway = GatewayHost::start_on(
        "alice",
        dir.path(),
        Arc::new(BuiltinTools),
        deny(),
        plain_facts(),
        true,
    )
    .unwrap();
    let address = gateway.socket.to_string_lossy().into_owned();
    assert!(address.starts_with("tcp://127.0.0.1:"), "{address}");

    let lease_file = gateway.lease_file.clone();
    let result = tokio::task::spawn_blocking(move || {
        let mut child = Command::new(env!("CARGO_BIN_EXE_moss-tool-gateway"))
            .env("MOSS_TOOL_SOCKET", &address)
            .env("MOSS_TOOL_LEASE_FILE", &lease_file)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        struct Kill(std::process::Child);
        impl Drop for Kill {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let mut stdin = child.stdin.take().unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let _guard = Kill(child);
        let init = ask(
            &mut stdin,
            &mut out,
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}),
        );
        let list = ask(&mut stdin, &mut out, json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}));
        drop(stdin);
        (init, list)
    })
    .await
    .unwrap();

    let (init, list) = result;
    assert_eq!(init["id"], 1);
    assert_eq!(init["result"]["serverInfo"]["name"], "moss");
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(list["id"], 2);
    assert_eq!(list["result"]["tools"][0]["name"], "current_time");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_gateway_program_dispatches_parallel_tool_calls_concurrently() {
    use moss_agents::approvals::Risk;
    use moss_agents::gateway::{ToolDef, ToolFuture, ToolHost};

    struct WriteHost;
    impl ToolHost for WriteHost {
        fn tools(&self, _: &str) -> Vec<ToolDef> {
            let mut def = moss_agents::builtins::current_time();
            def.name = "commitments_reject".into();
            def.facts.risk = Risk::Write;
            def.facts.family = None;
            vec![def]
        }
        fn call(&self, _: &str, _: &str, args: Value) -> ToolFuture {
            Box::pin(async move { Ok(format!("cleared {}", args["id"])) })
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let waiters: Waiters = Arc::default();
    let notify = Arc::new(tokio::sync::Notify::new());
    let w = waiters.clone();
    let n = notify.clone();
    let confirm: Confirm = Arc::new(move |_, args| {
        let (tx, rx) = tokio::sync::oneshot::channel();
        w.lock().unwrap().push((args["id"].as_u64().unwrap(), tx));
        n.notify_one();
        Box::pin(async move { Ok(rx.await.unwrap_or(Answer::Deny)) })
    });
    let gateway = GatewayHost::start_on(
        "alice",
        dir.path(),
        Arc::new(WriteHost),
        confirm,
        plain_facts(),
        true,
    )
    .unwrap();
    let address = gateway.socket.to_string_lossy().into_owned();
    let lease_file = gateway.lease_file.clone();

    let (ready_tx, ready_rx) = tokio::sync::oneshot::channel::<()>();
    let client = tokio::task::spawn_blocking(move || {
        let mut child = Command::new(env!("CARGO_BIN_EXE_moss-tool-gateway"))
            .env("MOSS_TOOL_SOCKET", &address)
            .env("MOSS_TOOL_LEASE_FILE", &lease_file)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        struct Kill(std::process::Child);
        impl Drop for Kill {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let mut stdin = child.stdin.take().unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let _guard = Kill(child);
        let _ = ask(
            &mut stdin,
            &mut out,
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}),
        );
        // Send 5 tool calls without reading replies between them.
        for i in 1..=5 {
            writeln!(
                stdin,
                "{}",
                json!({"jsonrpc":"2.0","id":100 + i,"method":"tools/call","params":{"name":"commitments_reject","arguments":{"id":i}}})
            )
            .unwrap();
        }
        stdin.flush().unwrap();
        let _ = ready_tx.send(());
        let mut results = std::collections::HashMap::new();
        for _ in 0..5 {
            let mut line = String::new();
            out.read_line(&mut line).unwrap();
            let v: Value = serde_json::from_str(&line).unwrap();
            results.insert(v["id"].as_u64().unwrap(), v["result"].clone());
        }
        drop(stdin);
        results
    });

    ready_rx.await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            if waiters.lock().unwrap().len() == 5 {
                break;
            }
            notify.notified().await;
        }
    })
    .await
    .expect("moss-tool-gateway blocked stdin on first tools/call");

    for (id, tx) in waiters.lock().unwrap().drain(..) {
        let _ = tx.send(if id == 3 { Answer::Deny } else { Answer::Allow });
    }
    let results = client.await.unwrap();
    for i in 1..=5 {
        let res = &results[&(100 + i)];
        assert_eq!(res["isError"], i == 3, "call {i}: {res}");
    }
}
