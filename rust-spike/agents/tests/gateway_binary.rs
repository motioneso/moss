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
