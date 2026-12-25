// The server's turn loop in front of the real runner library and a stand-in agent program that
// remembers only what its own process was told.
use super::replay::Saved;
use super::*;
use moss_agents::builtins::BuiltinTools;
use moss_agents::credential::Credential;
use moss_agents::driver::{AgentKind, Answer};
use moss_agents::runner::{
    plain_facts, AccountSetup, Runner as AgentRunner, RunnerConfig, TurnOptions,
};
use std::os::unix::fs::PermissionsExt;

/// Speaks Claude's stream format and answers with every message this process has seen.
const REMEMBERS: &str = r#"#!/usr/bin/env python3
import json, sys

seen = []
for line in sys.stdin:
    if not line.strip():
        continue
    msg = json.loads(line)
    if msg.get("type") == "control_request":
        print(json.dumps({"type": "control_response", "response": {
            "subtype": "success", "request_id": msg["request_id"], "response": {}}}), flush=True)
    elif msg.get("type") == "user":
        seen.append(msg["message"]["content"][0]["text"])
        print(json.dumps({"type": "result", "is_error": False,
            "result": "I know: " + " | ".join(seen)}), flush=True)
"#;

/// A data folder for the runner, which refuses one under /tmp.
struct RunnerRoot(std::path::PathBuf);
impl RunnerRoot {
    fn new() -> Self {
        let name = format!(".js784-{}", uuid::Uuid::new_v4());
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(name);
        std::fs::create_dir(&root).unwrap();
        Self(root)
    }
}
impl Drop for RunnerRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// F-11-1: a changed sign-in restarts the agent between two messages of one conversation. The
/// second message must still reach an agent that knows the first.
#[test]
#[ignore = "F-11-1: fails while the bug exists"]
fn an_agent_restarted_between_messages_still_knows_the_conversation() {
    second_reply_knows_the_first_message(true);
}

/// The same two messages with no restart, so the proof above is about the restart alone.
#[test]
fn an_agent_left_running_knows_the_conversation() {
    second_reply_knows_the_first_message(false);
}

fn second_reply_knows_the_first_message(change_sign_in: bool) {
    let rig = Rig::new();
    let program = rig.root.join("stand-in-agent");
    std::fs::write(&program, REMEMBERS).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let home = rig.root.join("home");
    std::fs::create_dir(&home).unwrap();
    let runner_root = RunnerRoot::new();
    let agents = AgentRunner::new(
        RunnerConfig {
            root: runner_root.0.clone(),
            gateway_bin: "/bin/true".into(),
            confine_bin: None,
        },
        Arc::new(BuiltinTools),
        plain_facts(),
    );
    let setup = AccountSetup {
        kind: AgentKind::Claude,
        program,
        sign_in_home: home,
        person_home: true,
        model: None,
    };
    let data = RunnerShellData::with_store(
        rig.root.clone(),
        ME.into(),
        Arc::new(Tools(AtomicUsize::new(0))),
        Limits::default(),
        Arc::new(Saved::default()),
    );
    let listener = rig.listener.try_clone().unwrap();
    let task = std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            for sign_in in ["first", "second"] {
                // The server sends the saved sign-in to the runner before each message.
                let sign_in = if change_sign_in { sign_in } else { "first" };
                agents
                    .configure(
                        ME,
                        Some(Credential::Subscription {
                            token: sign_in.into(),
                        }),
                    )
                    .await
                    .unwrap();
                let mut socket = Runner::accept(&listener);
                let outcome = agents
                    .chat_with_bridge(
                        ME,
                        &setup,
                        socket.chat["text"].as_str().unwrap(),
                        &(Arc::new(|_| {}) as moss_agents::driver::EventSink),
                        Arc::new(|_| Box::pin(async { Ok(Answer::Deny) })),
                        TurnOptions {
                            fresh_conversation: socket.chat["fresh_conversation"] == true,
                            ..TurnOptions::default()
                        },
                    )
                    .await
                    .unwrap();
                socket.send(json!({"event": "done", "text": outcome.text}));
            }
            agents.stop(ME).await;
        });
    });
    let ask = |text: &str| {
        data.send_message(&SendMessage {
            text: text.into(),
            ..Default::default()
        })
        .unwrap();
        let thread = wait_for(&data, "the reply", |t| !t.running);
        thread.messages.last().unwrap().text.clone()
    };
    assert!(
        ask("My dog is called Biscuit").contains("Biscuit"),
        "fixture"
    );
    let second = ask("What is my dog called?");
    task.join().unwrap();
    assert!(
        second.contains("Biscuit"),
        "the agent only knows its last message: {second}"
    );
}
