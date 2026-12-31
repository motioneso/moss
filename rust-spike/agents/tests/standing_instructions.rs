//! End-to-end runner tests proving standing instructions reach every agent kind
//! (Claude, Codex, OpenCode) on a new session, are not duplicated mid-session,
//! are re-sent on a fresh conversation, and carry no secret material.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use moss_agents::builtins::BuiltinTools;
use moss_agents::driver::{AgentKind, EventSink};
use moss_agents::runner::{
    plain_facts, AccountSetup, AskPerson, Runner, RunnerConfig, TurnOptions,
};

fn write_script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, body).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// Fake Claude CLI speaking `claude -p --input-format stream-json --output-format stream-json`.
const FAKE_CLAUDE: &str = r#"#!/usr/bin/env python3
import json, sys

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    t = msg.get("type")
    if t == "control_request":
        req_id = msg["request_id"]
        print(json.dumps({
            "type": "control_response",
            "response": {"subtype": "success", "request_id": req_id, "response": {}}
        }), flush=True)
    elif t == "user":
        text = msg["message"]["content"][0]["text"]
        print(json.dumps({
            "type": "result",
            "is_error": False,
            "result": text,
        }), flush=True)
"#;

/// Fake Codex CLI speaking `codex app-server` JSON-RPC 2.0.
const FAKE_CODEX: &str = r#"#!/usr/bin/env python3
import json, sys

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    if method == "initialize":
        print(json.dumps({"jsonrpc": "2.0", "id": req_id, "result": {}}), flush=True)
    elif method == "initialized":
        continue
    elif method == "thread/start":
        print(json.dumps({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {"thread": {"id": "th-1"}, "model": "fake-codex"}
        }), flush=True)
    elif method == "turn/start":
        text = msg["params"]["input"][0]["text"]
        print(json.dumps({"jsonrpc": "2.0", "id": req_id, "result": {}}), flush=True)
        print(json.dumps({
            "jsonrpc": "2.0",
            "method": "item/agentMessage/delta",
            "params": {"delta": text}
        }), flush=True)
        print(json.dumps({
            "jsonrpc": "2.0",
            "method": "turn/completed",
            "params": {"turn": {"status": "completed"}}
        }), flush=True)
"#;

/// Fake OpenCode CLI speaking `opencode acp` JSON-RPC 2.0.
const FAKE_OPENCODE: &str = r#"#!/usr/bin/env python3
import json, sys

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    if method == "initialize":
        print(json.dumps({"jsonrpc": "2.0", "id": req_id, "result": {}}), flush=True)
    elif method == "session/new":
        print(json.dumps({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {"sessionId": "s-1", "models": {"currentModelId": "fake-opencode"}}
        }), flush=True)
    elif method == "session/prompt":
        text = msg["params"]["prompt"][0]["text"]
        print(json.dumps({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {"update": {"sessionUpdate": "agent_message_chunk", "content": {"text": text}}}
        }), flush=True)
        print(json.dumps({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {"stopReason": "end_turn"}
        }), flush=True)
"#;

async fn assert_agent_receives_standing_instructions(kind: AgentKind, script: &str) {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let root = dir.path().join("runner");
    let home = dir.path().join("signin");
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&bin).unwrap();

    let program = write_script(&bin, "fake-agent", script);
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
    let events: EventSink = Arc::new(|_| {});
    let ask: AskPerson = Arc::new(|_| Box::pin(async { Ok(moss_agents::driver::Answer::Deny) }));

    let standing = "You are Moss, Ben's personal assistant.\nToday is 2026-12-16 (America/Los_Angeles).\nInstalled and enabled modules: Tasks.\n\nHow to work:\n- Answer short and plain.";

    // Turn 1: fresh session receives standing instructions wrapped in <moss-instructions>.
    let turn1 = runner
        .chat_with_bridge(
            "alice",
            &setup,
            "Hello Moss",
            &events,
            ask.clone(),
            TurnOptions {
                instructions: Some(standing.into()),
                ..TurnOptions::default()
            },
        )
        .await
        .expect("turn 1 should succeed");
    assert!(
        turn1.text.contains("<moss-instructions>"),
        "{kind:?}: turn 1 missing opening tag: {}",
        turn1.text
    );
    assert!(
        turn1
            .text
            .contains("You are Moss, Ben's personal assistant."),
        "{kind:?}: turn 1 missing standing instructions: {}",
        turn1.text
    );
    assert!(
        turn1.text.contains("Hello Moss"),
        "{kind:?}: turn 1 missing user message"
    );
    // Secret hygiene: no runner secrets or credentials in the delivered prompt.
    for secret_marker in [
        "MOSS_TOOL_LEASE",
        "DATABASE_URL",
        "MOSS_AUTH_SECRET",
        "MOSS_ENCRYPTION_KEY",
        "Bearer ",
    ] {
        assert!(
            !turn1.text.contains(secret_marker),
            "{kind:?}: prompt leaked secret marker {secret_marker}"
        );
    }

    // Turn 2: same session does not duplicate standing instructions.
    let turn2 = runner
        .chat_with_bridge(
            "alice",
            &setup,
            "Follow up",
            &events,
            ask.clone(),
            TurnOptions {
                instructions: Some(standing.into()),
                ..TurnOptions::default()
            },
        )
        .await
        .expect("turn 2 should succeed");
    assert!(
        !turn2.text.contains("<moss-instructions>"),
        "{kind:?}: turn 2 should not repeat standing instructions: {}",
        turn2.text
    );
    assert_eq!(turn2.text, "Follow up");

    // Turn 2b: changed instructions (a new assistant name and the person's own lines) reach the
    // same session on the next turn, once.
    let renamed = format!(
        "{}\n\nThe person's own instructions:\nCall me Captain.",
        standing.replace("You are Moss,", "You are Juniper,")
    );
    for (message, expect_block) in [("Rename check", true), ("Again", false)] {
        let turn = runner
            .chat_with_bridge(
                "alice",
                &setup,
                message,
                &events,
                ask.clone(),
                TurnOptions {
                    instructions: Some(renamed.clone()),
                    ..TurnOptions::default()
                },
            )
            .await
            .expect("renamed turn should succeed");
        if expect_block {
            assert!(
                turn.text.contains("<moss-instructions>")
                    && turn
                        .text
                        .contains("You are Juniper, Ben's personal assistant.")
                    && turn.text.contains("Call me Captain.")
                    && turn.text.ends_with(message),
                "{kind:?}: changed instructions must reach the next turn: {}",
                turn.text
            );
        } else {
            assert_eq!(
                turn.text, message,
                "{kind:?}: unchanged instructions repeated"
            );
        }
    }

    // Turn 3: fresh_conversation starts a new session and delivers standing instructions again.
    let turn3 = runner
        .chat_with_bridge(
            "alice",
            &setup,
            "New thread",
            &events,
            ask,
            TurnOptions {
                fresh_conversation: true,
                instructions: Some(standing.into()),
                ..TurnOptions::default()
            },
        )
        .await
        .expect("turn 3 should succeed");
    assert!(
        turn3.text.contains("<moss-instructions>"),
        "{kind:?}: fresh conversation must receive standing instructions: {}",
        turn3.text
    );
    assert!(turn3.text.contains("New thread"));

    runner.stop("alice").await;
}

#[tokio::test]
async fn claude_session_receives_standing_instructions() {
    assert_agent_receives_standing_instructions(AgentKind::Claude, FAKE_CLAUDE).await;
}

#[tokio::test]
async fn codex_session_receives_standing_instructions() {
    assert_agent_receives_standing_instructions(AgentKind::Codex, FAKE_CODEX).await;
}

#[tokio::test]
async fn opencode_session_receives_standing_instructions() {
    assert_agent_receives_standing_instructions(AgentKind::Acp, FAKE_OPENCODE).await;
}

/// Fake Claude CLI whose first run fails with an error and whose second run succeeds, proving
/// error recovery restarts the session and still delivers standing instructions.
const FAKE_CLAUDE_FAIL_ONCE: &str = r#"#!/usr/bin/env python3
import json, os, sys

marker = os.path.join(os.getcwd(), "failed_once")
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    t = msg.get("type")
    if t == "control_request":
        req_id = msg["request_id"]
        print(json.dumps({
            "type": "control_response",
            "response": {"subtype": "success", "request_id": req_id, "response": {}}
        }), flush=True)
    elif t == "user":
        if not os.path.exists(marker):
            with open(marker, "w") as f:
                f.write("1")
            print(json.dumps({
                "type": "result",
                "is_error": True,
                "result": "transient failure",
            }), flush=True)
            sys.exit(1)
        text = msg["message"]["content"][0]["text"]
        print(json.dumps({
            "type": "result",
            "is_error": False,
            "result": text,
        }), flush=True)
"#;

#[tokio::test]
async fn failed_first_turn_resets_session_and_next_turn_receives_standing_instructions() {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let root = dir.path().join("runner");
    let home = dir.path().join("signin");
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&bin).unwrap();

    let program = write_script(&bin, "fake-claude-fail-once", FAKE_CLAUDE_FAIL_ONCE);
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
        kind: AgentKind::Claude,
        record: None,
        program,
        sign_in_home: home,
        person_home: true,
        model: None,
        effort: None,
        decision_id: None,
    };
    let events: EventSink = Arc::new(|_| {});
    let ask: AskPerson = Arc::new(|_| Box::pin(async { Ok(moss_agents::driver::Answer::Deny) }));
    let standing = "You are Moss, Ben's personal assistant.";

    let first = runner
        .chat_with_bridge(
            "alice",
            &setup,
            "First attempt",
            &events,
            ask.clone(),
            TurnOptions {
                instructions: Some(standing.into()),
                ..TurnOptions::default()
            },
        )
        .await;
    assert!(first.is_err(), "first turn should fail");

    let second = runner
        .chat_with_bridge(
            "alice",
            &setup,
            "Second attempt",
            &events,
            ask,
            TurnOptions {
                instructions: Some(standing.into()),
                ..TurnOptions::default()
            },
        )
        .await
        .expect("second turn after error recovery should succeed");
    assert!(second.text.contains("<moss-instructions>"));
    assert!(second.text.contains(standing));
    assert!(second.text.contains("Second attempt"));

    runner.stop("alice").await;
}
