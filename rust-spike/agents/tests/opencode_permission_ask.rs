//! Every OpenCode launch tells OpenCode to ask before shell, edit and web use, including after
//! an API-key provider config is merged in.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Arc;

use moss_agents::builtins::BuiltinTools;
use moss_agents::credential::Credential;
use moss_agents::driver::{AgentKind, Answer, EventSink};
use moss_agents::runner::{
    plain_facts, AccountSetup, AskPerson, Runner, RunnerConfig, TurnOptions,
};

/// Reports the OPENCODE_CONFIG_CONTENT it was launched with.
const FAKE_OPENCODE: &str = r#"#!/usr/bin/env python3
import json, os, sys

def send(value):
    print(json.dumps(dict(value, jsonrpc="2.0")), flush=True)

for line in sys.stdin:
    msg = json.loads(line)
    method, req_id = msg.get("method"), msg.get("id")
    if method == "initialize":
        send({"id": req_id, "result": {}})
    elif method == "session/new":
        send({"id": req_id, "result": {"sessionId": "s-1", "models": {"currentModelId": "fake"}}})
    elif method == "session/prompt":
        send({"method": "session/update", "params": {"update": {
            "sessionUpdate": "agent_message_chunk",
            "content": {"text": os.environ.get("OPENCODE_CONFIG_CONTENT", "")}}}})
        send({"id": req_id, "result": {"stopReason": "end_turn"}})
"#;

/// The global rules and the agent's own rules both ask, helpers are off, and no key is present
/// that stops OpenCode 1 from starting.
fn rules_ask(config: &serde_json::Value, agent: &str) -> bool {
    let asks = |rules: &serde_json::Value| {
        ["bash", "edit", "webfetch", "websearch"]
            .iter()
            .all(|action| rules[action] == "ask")
            && rules["task"] == "deny"
    };
    asks(&config["permission"])
        && (agent.is_empty() || asks(&config["agent"][agent]["permission"]))
        && ["build", "plan"]
            .iter()
            .all(|mode| asks(&config["mode"][mode]["permission"]))
        && config["default_agent"] == "build"
        && config.get("permissions").is_none()
        && config.get("agents").is_none()
}

async fn launch_config(credential: Option<Credential>) -> serde_json::Value {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let [root, home, bin] = ["runner", "signin", "bin"].map(|name| dir.path().join(name));
    for folder in [&root, &home, &bin] {
        std::fs::create_dir_all(folder).unwrap();
    }
    let program = bin.join("fake-opencode");
    std::fs::write(&program, FAKE_OPENCODE).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let runner = Runner::new(
        RunnerConfig {
            root,
            gateway_bin: PathBuf::from("/bin/true"),
            confine_bin: None,
        },
        Arc::new(BuiltinTools),
        plain_facts(),
    );
    if let Some(credential) = credential {
        runner.configure("alice", Some(credential)).await.unwrap();
    }
    let setup = AccountSetup {
        kind: AgentKind::Acp,
        record: moss_agents::launch::built_in("opencode"),
        program,
        sign_in_home: home,
        person_home: true,
        model: None,
        effort: None,
        decision_id: None,
    };
    let ask: AskPerson = Arc::new(|_| Box::pin(async { Ok(Answer::Deny) }));
    let events: EventSink = Arc::new(|_| {});
    let out = runner
        .chat_with_bridge("alice", &setup, "hi", &events, ask, TurnOptions::default())
        .await
        .expect("turn should succeed");
    runner.stop("alice").await;
    serde_json::from_str(&out.text).expect("OPENCODE_CONFIG_CONTENT is JSON")
}

#[tokio::test]
async fn a_cli_signed_in_opencode_launch_asks_before_shell_edit_and_web() {
    let config = launch_config(None).await;
    for agent in ["", "build", "plan", "general", "explore"] {
        assert!(rules_ask(&config, agent), "{agent:?}: {config}");
    }
}

#[tokio::test]
async fn an_api_key_opencode_launch_keeps_ask_rules_beside_the_provider() {
    let config = launch_config(Some(Credential::Compatible {
        key: "test-key".into(),
        address: "http://127.0.0.1:9".into(),
    }))
    .await;
    assert_eq!(config["provider"]["moss"]["name"], "Moss");
    for agent in ["", "build", "plan", "general", "explore"] {
        assert!(rules_ask(&config, agent), "{agent:?}: {config}");
    }
}
