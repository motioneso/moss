//! A delete the agent reports for its own tool asks the person, also inside the work folder.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use moss_agents::builtins::BuiltinTools;
use moss_agents::driver::{AgentKind, Answer, EventSink};
use moss_agents::runner::{
    plain_facts, AccountSetup, ApprovalCard, AskPerson, Runner, RunnerConfig, TurnOptions,
};

/// The message is `<change> <where>`: the reported change and the folder it is in. The reply is
/// the decision Moss sent back.
const FAKE_CODEX: &str = r#"#!/usr/bin/env python3
import json, sys

def send(value):
    print(json.dumps(value), flush=True)

cwd = None
for line in sys.stdin:
    msg = json.loads(line)
    method, req_id = msg.get("method"), msg.get("id")
    if method == "initialize":
        send({"id": req_id, "result": {}})
    elif method == "thread/start":
        cwd = msg["params"]["cwd"]
        send({"id": req_id, "result": {"thread": {"id": "th-1"}, "model": "fake"}})
    elif method == "turn/start":
        send({"id": req_id, "result": {}})
        change, place = msg["params"]["input"][0]["text"].split()[-2:]
        root = cwd if place == "inside" else "/srv/elsewhere"
        send({"method": "item/started", "params": {"item": {
            "type": "fileChange", "id": "item-1", "status": "inProgress",
            "changes": [{"path": root + "/a.txt", "diff": "", "kind": {"type": change}}]}}})
        send({"id": "ask-1", "method": "item/fileChange/requestApproval",
              "params": {"itemId": "item-1", "grantRoot": root}})
        decision = json.loads(sys.stdin.readline())["result"]["decision"]
        send({"method": "item/agentMessage/delta", "params": {"delta": decision}})
        send({"method": "turn/completed", "params": {"turn": {"status": "completed"}}})
"#;

const FAKE_OPENCODE: &str = r#"#!/usr/bin/env python3
import json, sys

def send(value):
    print(json.dumps(dict(value, jsonrpc="2.0")), flush=True)

cwd = None
for line in sys.stdin:
    msg = json.loads(line)
    method, req_id = msg.get("method"), msg.get("id")
    if method == "initialize":
        send({"id": req_id, "result": {}})
    elif method == "session/new":
        cwd = msg["params"]["cwd"]
        send({"id": req_id, "result": {"sessionId": "s-1", "models": {"currentModelId": "fake"}}})
    elif method == "session/prompt":
        change, place = msg["params"]["prompt"][0]["text"].split()[-2:]
        root = cwd if place == "inside" else "/srv/elsewhere"
        call = {"toolCallId": "call-1", "kind": "delete" if change == "delete" else "edit",
                "title": "Change a file", "_meta": {"toolName": "edit"},
                "rawInput": {}, "locations": [{"path": root + "/a.txt"}]}
        send({"method": "session/update", "params": {"update": dict(call, sessionUpdate="tool_call")}})
        asked = {"toolCallId": "call-1", "locations": call["locations"], "rawInput": {}}
        send({"id": "ask-1", "method": "session/request_permission", "params": {
            "toolCall": asked,
            "options": [{"optionId": "accept", "kind": "allow_once"},
                        {"optionId": "decline", "kind": "reject_once"}]}})
        decision = json.loads(sys.stdin.readline())["result"]["outcome"]["optionId"]
        send({"method": "session/update", "params": {"update": {
            "sessionUpdate": "agent_message_chunk", "content": {"text": decision}}}})
        send({"id": req_id, "result": {"stopReason": "end_turn"}})
"#;

/// Claude has no delete tool. It deletes with a command. The reply is the decision Moss sent back.
const FAKE_CLAUDE: &str = r#"#!/usr/bin/env python3
import json, os, sys

def send(value):
    print(json.dumps(value), flush=True)

for line in sys.stdin:
    msg = json.loads(line)
    if msg.get("type") == "control_request":
        send({"type": "control_response", "response": {
            "subtype": "success", "request_id": msg["request_id"], "response": {}}})
    elif msg.get("type") == "user":
        send({"type": "control_request", "request_id": "ask-1", "request": {
            "subtype": "can_use_tool", "tool_name": "Bash", "tool_use_id": "call-1",
            "input": {"command": "rm " + os.getcwd() + "/a.txt"}}})
        answer = json.loads(sys.stdin.readline())["response"]["response"]["behavior"]
        send({"type": "result", "is_error": False, "result": answer})
"#;

/// Runs one turn and denies every card. Returns the agent's decision and the cards.
async fn turn(kind: AgentKind, script: &str, message: &str) -> (String, Vec<ApprovalCard>) {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let [root, home, bin] = ["runner", "signin", "bin"].map(|name| dir.path().join(name));
    for folder in [&root, &home, &bin] {
        std::fs::create_dir_all(folder).unwrap();
    }
    let program = bin.join("fake-agent");
    std::fs::write(&program, script).unwrap();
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
    let setup = AccountSetup {
        kind,
        record: (kind == AgentKind::Acp)
            .then(|| moss_agents::launch::built_in("opencode").unwrap()),
        program,
        sign_in_home: home,
        person_home: true,
        model: None,
        effort: None,
        decision_id: None,
    };
    let cards: Arc<Mutex<Vec<ApprovalCard>>> = Arc::default();
    let seen = cards.clone();
    let ask: AskPerson = Arc::new(move |card| {
        seen.lock().unwrap().push(card);
        Box::pin(async { Ok(Answer::Deny) })
    });
    let events: EventSink = Arc::new(|_| {});
    let outcome = runner
        .chat_with_bridge(
            "alice",
            &setup,
            message,
            &events,
            ask,
            TurnOptions::default(),
        )
        .await
        .expect("turn should succeed");
    let cards = cards.lock().unwrap().clone();
    (outcome.text, cards)
}

#[tokio::test]
async fn a_reported_delete_asks_inside_the_work_folder() {
    for (kind, script) in [
        (AgentKind::Codex, FAKE_CODEX),
        (AgentKind::Acp, FAKE_OPENCODE),
    ] {
        let (decision, cards) = turn(kind, script, "delete inside").await;
        assert_eq!(decision, "decline", "{kind:?}");
        assert_eq!(cards.len(), 1, "{kind:?}");
        assert!(cards[0].delete_only, "{kind:?}");

        // An OpenCode file change asks the person, who refuses here. Codex's update inside runs.
        let (decision, cards) = turn(kind, script, "update inside").await;
        if kind == AgentKind::Acp {
            assert_eq!(decision, "decline", "{kind:?}");
            assert_eq!(cards.len(), 1, "{kind:?}");
            assert!(!cards[0].delete_only, "{kind:?}");
        } else {
            assert_eq!(decision, "accept", "{kind:?}");
            assert!(cards.is_empty(), "{kind:?}");
        }

        // Outside the work folder the change asks anyway, so the switch lifts nothing.
        let (decision, cards) = turn(kind, script, "delete elsewhere").await;
        assert_eq!(decision, "decline", "{kind:?}");
        assert_eq!(cards.len(), 1, "{kind:?}");
        assert!(!cards[0].delete_only, "{kind:?}");
    }
}

#[tokio::test]
async fn a_claude_delete_command_asks_whatever_the_delete_switch_says() {
    let (decision, cards) = turn(AgentKind::Claude, FAKE_CLAUDE, "delete inside").await;
    assert_eq!(decision, "deny");
    assert_eq!(cards.len(), 1);
    // Only a delete-only card is answered for a person whose switch is off.
    assert!(!cards[0].delete_only);
}
