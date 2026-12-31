//! Claude Code, driven through its own stream mode.
//!
//! `claude -p --input-format stream-json --output-format stream-json` keeps one process open
//! for many turns. Each tool ask arrives as a `can_use_tool` control request on stdout and is
//! answered on stdin, because `--permission-prompt-tool stdio` routes asks to us. This is the
//! same wire the Node Agent SDK speaks, so no Node adapter is needed.

use std::time::Duration;

use serde_json::{json, Value};

use crate::driver::*;
use crate::transport::JsonLines;

const TURN_QUIET: Duration = Duration::from_secs(600);

pub struct ClaudeSession {
    lines: JsonLines,
    approver: Approver,
    pub model: String,
    next_control: u64,
}

/// The model and effort flags for a Claude launch. Credentials never enter argv; they reach
/// the process only through its launch environment.
fn base_args(spec: &LaunchSpec) -> Vec<String> {
    let mut args: Vec<String> = [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--permission-prompt-tool",
        "stdio",
        "--permission-mode",
        "default",
        // No user or project settings, hooks or memory files: the chat persona comes from
        // Moss, and another program's settings must not widen what the agent may do.
        "--setting-sources",
        "",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    // With no model named, Claude uses the person's own default.
    if let Some(m) = &spec.model {
        args.extend(["--model".into(), m.clone()]);
    }
    if let Some(effort) = spec.effort {
        args.extend(["--effort".into(), effort.as_str().into()]);
    }
    args
}

impl ClaudeSession {
    pub async fn start(spec: &LaunchSpec, approver: Approver) -> Result<Self, AgentError> {
        let mut args = base_args(spec);
        let model = spec.model.clone().unwrap_or_else(|| "default".into());
        if let Some(tools) = &spec.tools {
            let env: serde_json::Map<String, Value> = tools
                .env
                .iter()
                .map(|(k, v)| (k.clone(), Value::String(v.clone())))
                .collect();
            let config = json!({"mcpServers": {"moss": {
                "type": "stdio",
                "command": tools.command,
                "args": tools.args,
                "env": env,
            }}});
            args.push("--mcp-config".into());
            args.push(config.to_string());
            args.push("--strict-mcp-config".into());
        }

        let lines = JsonLines::spawn(spec, &args)?;
        let mut s = Self {
            lines,
            approver,
            model,
            next_control: 1,
        };
        s.control("initialize", json!({})).await?;
        Ok(s)
    }

    async fn control(&mut self, subtype: &str, extra: Value) -> Result<(), AgentError> {
        let id = format!("moss-{}", self.next_control);
        self.next_control += 1;
        let mut request = json!({"subtype": subtype});
        if let (Some(r), Some(e)) = (request.as_object_mut(), extra.as_object()) {
            r.extend(e.clone());
        }
        self.lines
            .send(&json!({"type": "control_request", "request_id": id, "request": request}))
            .await?;
        loop {
            let v = self.lines.recv(Duration::from_secs(60)).await?;
            if v["type"] == "control_response" && v["response"]["request_id"] == id.as_str() {
                if v["response"]["subtype"] == "error" {
                    return Err(AgentError::Rpc(format!(
                        "{subtype}: {}",
                        v["response"]["error"]
                    )));
                }
                return Ok(());
            }
        }
    }

    pub async fn prompt(
        &mut self,
        text: &str,
        events: &EventSink,
    ) -> Result<TurnOutcome, AgentError> {
        self.lines
            .send(&json!({
                "type": "user",
                "message": {"role": "user", "content": [{"type": "text", "text": text}]},
                "parent_tool_use_id": null,
                "session_id": "",
            }))
            .await?;

        let mut tools_used = Vec::new();
        let mut started_tools = std::collections::HashSet::new();
        let mut unnamed_tools_started_in_msg: usize = 0;
        let mut saw_stream_event = false;
        let mut streamed_text = false;
        let mut text_out = String::new();
        loop {
            let v = self.lines.recv(TURN_QUIET).await?;
            match v["type"].as_str() {
                Some("stream_event") => {
                    saw_stream_event = true;
                    let ev = &v["event"];
                    match ev["type"].as_str() {
                        Some("message_start") => {
                            streamed_text = false;
                            unnamed_tools_started_in_msg = 0;
                            let u = &ev["message"]["usage"];
                            let input_tokens = u["input_tokens"].as_u64();
                            let output_tokens = u["output_tokens"].as_u64();
                            let cached_input_tokens = u["cache_read_input_tokens"].as_u64();
                            let reasoning_tokens =
                                u["output_tokens_details"]["thinking_tokens"].as_u64();
                            if input_tokens.is_some()
                                || output_tokens.is_some()
                                || cached_input_tokens.is_some()
                                || reasoning_tokens.is_some()
                            {
                                events(AgentEvent::Usage {
                                    input_tokens,
                                    output_tokens,
                                    cached_input_tokens,
                                    reasoning_tokens,
                                });
                            }
                        }
                        Some("message_delta") => {
                            let u = &ev["usage"];
                            let input_tokens = u["input_tokens"].as_u64();
                            let output_tokens = u["output_tokens"].as_u64();
                            let cached_input_tokens = u["cache_read_input_tokens"].as_u64();
                            let reasoning_tokens =
                                u["output_tokens_details"]["thinking_tokens"].as_u64();
                            if input_tokens.is_some()
                                || output_tokens.is_some()
                                || cached_input_tokens.is_some()
                                || reasoning_tokens.is_some()
                            {
                                events(AgentEvent::Usage {
                                    input_tokens,
                                    output_tokens,
                                    cached_input_tokens,
                                    reasoning_tokens,
                                });
                            }
                        }
                        Some("content_block_start") => {
                            let block = &ev["content_block"];
                            if block["type"] == "tool_use" {
                                let id = block["id"].as_str().unwrap_or_default().to_string();
                                let name = block["name"].as_str().unwrap_or_default().to_string();
                                let is_new = if id.is_empty() {
                                    unnamed_tools_started_in_msg += 1;
                                    true
                                } else {
                                    started_tools.insert(id.clone())
                                };
                                if is_new {
                                    events(AgentEvent::ToolStarted {
                                        id,
                                        name: name.clone(),
                                    });
                                    tools_used.push(name);
                                }
                            }
                        }
                        Some("content_block_delta") => {
                            let delta = &ev["delta"];
                            if delta["type"] == "text_delta" {
                                let t = delta["text"].as_str().unwrap_or_default();
                                if !t.is_empty() {
                                    streamed_text = true;
                                    events(AgentEvent::Text {
                                        delta: t.to_string(),
                                    });
                                    text_out.push_str(t);
                                }
                            }
                        }
                        _ => {}
                    }
                }
                Some("assistant") => {
                    let mut unnamed_seen = 0usize;
                    for block in v["message"]["content"].as_array().into_iter().flatten() {
                        match block["type"].as_str() {
                            Some("text") if !streamed_text => {
                                let t = block["text"].as_str().unwrap_or_default();
                                if !t.is_empty() {
                                    streamed_text = true;
                                    events(AgentEvent::Text {
                                        delta: t.to_string(),
                                    });
                                    text_out.push_str(t);
                                }
                            }
                            Some("tool_use") => {
                                let id = block["id"].as_str().unwrap_or_default().to_string();
                                let name = block["name"].as_str().unwrap_or_default().to_string();
                                let is_new = if id.is_empty() {
                                    unnamed_seen += 1;
                                    if unnamed_seen > unnamed_tools_started_in_msg {
                                        unnamed_tools_started_in_msg = unnamed_seen;
                                        true
                                    } else {
                                        false
                                    }
                                } else {
                                    started_tools.insert(id.clone())
                                };
                                if is_new {
                                    events(AgentEvent::ToolStarted {
                                        id,
                                        name: name.clone(),
                                    });
                                    tools_used.push(name);
                                }
                            }
                            _ => {}
                        }
                    }
                    // When `--include-partial-messages` is active, `message_start` resets
                    // `streamed_text` between messages; keeping it true here prevents duplicate
                    // emissions if multiple `assistant` snapshots arrive for the same message.
                    if !saw_stream_event {
                        streamed_text = false;
                        unnamed_tools_started_in_msg = 0;
                    }
                }
                Some("user") => {
                    for block in v["message"]["content"].as_array().into_iter().flatten() {
                        if block["type"] == "tool_result" {
                            events(AgentEvent::ToolFinished {
                                id: block["tool_use_id"].as_str().unwrap_or_default().into(),
                                ok: block["is_error"] != true,
                            });
                        }
                    }
                }
                Some("control_request") => self.answer_control(&v).await?,
                Some("result") => {
                    if v["is_error"] == true {
                        let msg = v["result"].as_str().unwrap_or("turn failed").to_string();
                        if msg.contains("login") || msg.contains("auth") || msg.contains("401") {
                            return Err(AgentError::NotSignedIn(msg));
                        }
                        return Err(AgentError::Rpc(msg));
                    }
                    let final_text = v["result"].as_str().map(str::to_string).unwrap_or(text_out);
                    let (usage, model) = result_usage(&v);
                    return Ok(TurnOutcome {
                        text: final_text,
                        tools_used,
                        usage,
                        model,
                    });
                }
                _ => {}
            }
        }
    }

    async fn answer_control(&mut self, v: &Value) -> Result<(), AgentError> {
        let request_id = v["request_id"].clone();
        let req = &v["request"];
        let response = if req["subtype"] == "can_use_tool" {
            let input = req["input"].clone();
            let ask = PermissionAsk {
                tool_name: req["tool_name"].as_str().map(str::to_string),
                tool_call_id: req["tool_use_id"].as_str().unwrap_or_default().into(),
                title: req["tool_name"].as_str().unwrap_or_default().into(),
                paths: crate::policy::paths_in(&input),
                raw_input: input.clone(),
                kind: None,
                deletes: false,
            };
            match (self.approver)(ask).await {
                Answer::Allow => json!({"behavior": "allow", "updatedInput": input}),
                Answer::Deny => {
                    json!({"behavior": "deny", "message": "Moss did not allow this tool here."})
                }
            }
        } else {
            // Unknown control asks (hooks, dialogs) are refused; we registered none.
            return self
                .lines
                .send(&json!({"type": "control_response", "response": {
                    "subtype": "error", "request_id": request_id, "error": "not supported"}}))
                .await;
        };
        self.lines
            .send(&json!({"type": "control_response", "response": {
                "subtype": "success", "request_id": request_id, "response": response}}))
            .await
    }

    pub fn pid(&self) -> Option<u32> {
        self.lines.pid()
    }

    pub async fn shutdown(self) {
        self.lines.shutdown().await
    }
}

/// Counts and model from a result event. Input is `input_tokens` only, as in the old app, so
/// cached prompt tokens (reported separately) are not added. The model is the one that wrote the
/// most output.
fn result_usage(v: &Value) -> (Option<crate::driver::TurnUsage>, Option<String>) {
    let u = &v["usage"];
    let output = u["output_tokens"].as_u64();
    let input = u["input_tokens"].as_u64();
    let cached = u["cache_read_input_tokens"].as_u64();
    let reasoning = u["output_tokens_details"]["thinking_tokens"].as_u64();
    let usage = (input.is_some() || output.is_some() || cached.is_some() || reasoning.is_some())
        .then_some(crate::driver::TurnUsage {
            input_tokens: input,
            output_tokens: output,
            cached_input_tokens: cached,
            reasoning_tokens: reasoning,
        });
    let model = v["modelUsage"].as_object().and_then(|m| {
        m.iter()
            .max_by_key(|(_, u)| u["outputTokens"].as_u64().unwrap_or(0))
            .map(|(k, _)| k.clone())
    });
    (usage, model)
}

#[cfg(test)]
mod usage_tests {
    use super::*;

    /// A real result event captured from `claude -p` in the runner's stream-json mode.
    #[test]
    fn a_real_result_event_gives_counts_and_model() {
        let v: Value =
            serde_json::from_str(include_str!("../tests/fixtures/claude-result-event.json"))
                .unwrap();
        let (usage, model) = result_usage(&v);
        let usage = usage.unwrap();
        assert_eq!(usage.input_tokens, Some(2));
        assert_eq!(usage.output_tokens, Some(4));
        assert_eq!(usage.cached_input_tokens, Some(0));
        assert_eq!(usage.reasoning_tokens, Some(0));
        assert_eq!(model.as_deref(), Some("claude-haiku-5-5"));
    }

    #[test]
    fn no_usage_block_gives_none() {
        assert_eq!(result_usage(&json!({"type": "result"})), (None, None));
    }
}

#[cfg(test)]
mod effort_tests {
    use super::*;

    fn spec(effort: Option<EffortLevel>) -> LaunchSpec {
        LaunchSpec {
            kind: AgentKind::Claude,
            record: None,
            program: "/unused".into(),
            cwd: "/unused".into(),
            env: vec![],
            model: Some("sonnet".into()),
            effort,
            decision_id: Some(uuid::Uuid::nil()),
            tools: None,
            confinement: None,
        }
    }

    #[test]
    fn claude_receives_effort_and_never_a_credential_on_argv() {
        let args = base_args(&spec(Some(EffortLevel::XHigh)));
        let joined = args.join(" ");
        assert!(joined.contains("--model sonnet"));
        assert!(joined.contains("--effort xhigh"));
        let debug = format!("{:?}", spec(Some(EffortLevel::High)));
        assert!(debug.contains("decision_id"));
        assert!(debug.contains("effort"));
        assert!(!joined.contains("sk-"));
    }
}
