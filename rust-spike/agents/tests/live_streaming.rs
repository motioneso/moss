//! End-to-end runner tests proving streamed text and tool start/finish events flow through
//! every supported agent kind (Claude, Codex, OpenCode).

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use moss_agents::builtins::BuiltinTools;
use moss_agents::driver::{AgentEvent, AgentKind, EventSink};
use moss_agents::runner::{
    plain_facts, AccountSetup, AskPerson, Runner, RunnerConfig, TurnOptions,
};

fn write_script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, body).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// Fake Claude CLI emitting `--include-partial-messages` stream events followed by assistant
/// summary blocks, verifying no duplicate tool_started or text deltas are emitted.
const FAKE_CLAUDE_STREAM: &str = r#"#!/usr/bin/env python3
import json, sys

assert "--include-partial-messages" in sys.argv, f"missing --include-partial-messages: {sys.argv}"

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
        print(json.dumps({
            "type": "stream_event",
            "event": {"type": "message_start", "message": {"id": "m1"}}
        }), flush=True)
        print(json.dumps({
            "type": "stream_event",
            "event": {
                "type": "content_block_start",
                "index": 0,
                "content_block": {"type": "tool_use", "id": "toolu_1", "name": "mcp__moss__tasks_list"}
            }
        }), flush=True)
        print(json.dumps({
            "type": "assistant",
            "message": {
                "content": [{"type": "tool_use", "id": "toolu_1", "name": "mcp__moss__tasks_list", "input": {}}]
            }
        }), flush=True)
        print(json.dumps({
            "type": "user",
            "message": {
                "content": [{"type": "tool_result", "tool_use_id": "toolu_1", "is_error": False, "content": "ok"}]
            }
        }), flush=True)
        print(json.dumps({
            "type": "stream_event",
            "event": {"type": "message_start", "message": {"id": "m2"}}
        }), flush=True)
        print(json.dumps({
            "type": "stream_event",
            "event": {"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "Moved "}}
        }), flush=True)
        print(json.dumps({
            "type": "stream_event",
            "event": {"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "2 tasks."}}
        }), flush=True)
        print(json.dumps({
            "type": "assistant",
            "message": {"content": [{"type": "text", "text": "Moved 2 tasks."}]}
        }), flush=True)
        print(json.dumps({
            "type": "result",
            "is_error": False,
            "result": "Moved 2 tasks.",
        }), flush=True)
"#;

/// Fake Codex CLI speaking `codex app-server` JSON-RPC 2.0 with tool lifecycle and text deltas.
const FAKE_CODEX_STREAM: &str = r#"#!/usr/bin/env python3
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
        print(json.dumps({"jsonrpc": "2.0", "id": req_id, "result": {}}), flush=True)
        print(json.dumps({
            "jsonrpc": "2.0",
            "method": "item/started",
            "params": {"item": {"id": "c-1", "type": "mcpToolCall", "server": "moss", "tool": "tasks_list"}}
        }), flush=True)
        print(json.dumps({
            "jsonrpc": "2.0",
            "method": "item/completed",
            "params": {"item": {"id": "c-1", "type": "mcpToolCall", "server": "moss", "tool": "tasks_list", "status": "completed", "error": None}}
        }), flush=True)
        print(json.dumps({
            "jsonrpc": "2.0",
            "method": "item/agentMessage/delta",
            "params": {"delta": "Moved "}
        }), flush=True)
        print(json.dumps({
            "jsonrpc": "2.0",
            "method": "item/agentMessage/delta",
            "params": {"delta": "2 tasks."}
        }), flush=True)
        print(json.dumps({
            "jsonrpc": "2.0",
            "method": "turn/completed",
            "params": {"turn": {"status": "completed"}}
        }), flush=True)
"#;

/// Fake OpenCode CLI speaking `opencode acp` JSON-RPC 2.0 with tool lifecycle and text chunks.
const FAKE_OPENCODE_STREAM: &str = r#"#!/usr/bin/env python3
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
        print(json.dumps({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {"update": {
                "sessionUpdate": "tool_call",
                "toolCallId": "oc-1",
                "_meta": {"toolName": "moss_tasks_list"},
                "title": "List tasks"
            }}
        }), flush=True)
        print(json.dumps({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {"update": {
                "sessionUpdate": "tool_call_update",
                "toolCallId": "oc-1",
                "status": "completed"
            }}
        }), flush=True)
        print(json.dumps({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {"update": {"sessionUpdate": "agent_message_chunk", "content": {"text": "Moved "}}}
        }), flush=True)
        print(json.dumps({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {"update": {"sessionUpdate": "agent_message_chunk", "content": {"text": "2 tasks."}}}
        }), flush=True)
        print(json.dumps({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {"stopReason": "end_turn"}
        }), flush=True)
"#;

async fn assert_streams_steps_and_text(kind: AgentKind, script: &str, expected_tool_name: &str) {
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

    let recorded: Arc<Mutex<Vec<AgentEvent>>> = Arc::default();
    let sink_rec = recorded.clone();
    let events: EventSink = Arc::new(move |ev| {
        sink_rec.lock().unwrap().push(ev);
    });
    let ask: AskPerson = Arc::new(|_| Box::pin(async { Ok(moss_agents::driver::Answer::Deny) }));

    let out = runner
        .chat_with_bridge(
            "alice",
            &setup,
            "Move my tasks",
            &events,
            ask,
            TurnOptions::default(),
        )
        .await
        .expect("turn succeeded");

    assert_eq!(out.text, "Moved 2 tasks.");
    assert_eq!(out.tools_used, vec![expected_tool_name.to_string()]);

    let evs = std::mem::take(&mut *recorded.lock().unwrap());
    assert_eq!(evs.len(), 4, "expected 4 events for {kind:?}, got {evs:?}");
    match &evs[0] {
        AgentEvent::ToolStarted { id, name } => {
            assert!(!id.is_empty());
            assert_eq!(name, expected_tool_name);
        }
        other => panic!("expected ToolStarted first, got {other:?}"),
    }
    match &evs[1] {
        AgentEvent::ToolFinished { id, ok } => {
            assert!(!id.is_empty());
            assert!(*ok);
        }
        other => panic!("expected ToolFinished second, got {other:?}"),
    }
    match (&evs[2], &evs[3]) {
        (AgentEvent::Text { delta: d1 }, AgentEvent::Text { delta: d2 }) => {
            assert_eq!(d1, "Moved ");
            assert_eq!(d2, "2 tasks.");
        }
        other => panic!("expected two Text deltas without duplicates, got {other:?}"),
    }
    runner.stop("alice").await;
}

#[tokio::test]
async fn claude_streams_partial_text_and_tool_events_without_duplicates() {
    assert_streams_steps_and_text(
        AgentKind::Claude,
        FAKE_CLAUDE_STREAM,
        "mcp__moss__tasks_list",
    )
    .await;
}

#[tokio::test]
async fn codex_streams_text_and_tool_events() {
    assert_streams_steps_and_text(AgentKind::Codex, FAKE_CODEX_STREAM, "mcp__moss__tasks_list")
        .await;
}

#[tokio::test]
async fn opencode_streams_text_and_tool_events() {
    assert_streams_steps_and_text(AgentKind::Acp, FAKE_OPENCODE_STREAM, "moss_tasks_list").await;
}
