//! Codex, driven through `codex app-server` (JSON-RPC 2.0, protocol v2).
//!
//! The Node `codex-acp` adapter Moss ships today is itself a client of this same app server, so
//! Rust talks to it directly. Command and file-change approvals arrive as server requests and
//! are answered with `accept` or `decline`. Codex keeps its own OS sandbox underneath.

use std::collections::HashMap;
use std::time::Duration;

use serde_json::{json, Value};

use crate::driver::*;
use crate::transport::{Inbound, JsonLines, JsonRpc};

const TURN_QUIET: Duration = Duration::from_secs(600);

pub struct CodexSession {
    rpc: JsonRpc,
    approver: Approver,
    thread_id: String,
    pub model: String,
    effort: Option<EffortLevel>,
    /// Files removed by each `fileChange` item, by item id.
    deletes: HashMap<String, Vec<String>>,
}

/// A TOML string literal. JSON string escapes are valid TOML basic-string escapes.
fn toml_str(s: &str) -> String {
    serde_json::to_string(s).expect("string")
}

/// Codex's highest effort is `xhigh`.
fn codex_effort(effort: EffortLevel) -> &'static str {
    match effort {
        EffortLevel::Max => EffortLevel::XHigh.as_str(),
        other => other.as_str(),
    }
}

/// Effort reaches Codex through both its launch config and the thread/turn protocol fields.
fn codex_args(effort: Option<EffortLevel>, servers: String) -> Vec<String> {
    let mut args = vec!["app-server".to_string(), "-c".into(), servers];
    if let Some(effort) = effort {
        args.extend([
            "-c".into(),
            format!("model_reasoning_effort={}", toml_str(codex_effort(effort))),
        ]);
    }
    args
}

fn thread_params(spec: &LaunchSpec) -> Value {
    let mut params = json!({
        "cwd": spec.cwd,
        "approvalPolicy": "on-request",
        "sandbox": "read-only",
        "ephemeral": true,
    });
    if let Some(m) = &spec.model {
        params["model"] = json!(m);
    }
    if let Some(effort) = spec.effort {
        params["config"] = json!({"model_reasoning_effort": codex_effort(effort)});
    }
    params
}

impl CodexSession {
    pub async fn start(spec: &LaunchSpec, approver: Approver) -> Result<Self, AgentError> {
        // The whole tool-server table is replaced, so servers from the person's own Codex
        // settings never start inside a Moss chat.
        let servers = match &spec.tools {
            Some(tools) => {
                let list = tools
                    .args
                    .iter()
                    .map(|a| toml_str(a))
                    .collect::<Vec<_>>()
                    .join(",");
                let env = tools
                    .env
                    .iter()
                    .map(|(k, v)| format!("{}={}", toml_str(k), toml_str(v)))
                    .collect::<Vec<_>>()
                    .join(",");
                format!(
                    "mcp_servers={{moss={{command={},args=[{list}],env={{{env}}}}}}}",
                    toml_str(&tools.command.to_string_lossy())
                )
            }
            None => "mcp_servers={}".into(),
        };
        let args = codex_args(spec.effort, servers);
        let lines = JsonLines::spawn(spec, &args)?;
        let mut rpc = JsonRpc::new(lines);
        let setup = Duration::from_secs(60);
        rpc.call(
            "initialize",
            json!({"clientInfo": {"name": "moss", "title": "Moss", "version": env!("CARGO_PKG_VERSION")}}),
            setup,
        )
        .await?;
        rpc.notify("initialized", json!({})).await?;

        // With no model named, Codex uses the person's own configured default. Its model list
        // is a built-in catalogue and does not say what their sign-in or provider accepts.
        let params = thread_params(spec);
        let started = rpc.call("thread/start", params, setup).await?;
        let model = started["model"]
            .as_str()
            .or(spec.model.as_deref())
            .unwrap_or("default")
            .to_string();
        let thread_id = started["thread"]["id"]
            .as_str()
            .ok_or_else(|| AgentError::Protocol(format!("thread/start gave no id: {started}")))?
            .to_string();
        Ok(Self {
            rpc,
            approver,
            thread_id,
            model,
            effort: spec.effort,
            deletes: HashMap::new(),
        })
    }

    pub async fn prompt(
        &mut self,
        text: &str,
        events: &EventSink,
    ) -> Result<TurnOutcome, AgentError> {
        let mut turn_params = json!({
            "threadId": self.thread_id,
            "input": [{"type": "text", "text": text}],
        });
        if let Some(effort) = self.effort {
            turn_params["effort"] = json!(codex_effort(effort));
        }
        let turn_req = self.rpc.start_request("turn/start", turn_params).await?;
        let mut tools_used = Vec::new();
        let mut text_out = String::new();
        // Each update reports the latest model call; the turn's count is their sum.
        let (mut input, mut output, mut cached, mut reasoning): (
            Option<u64>,
            Option<u64>,
            Option<u64>,
            Option<u64>,
        ) = (None, None, None, None);
        loop {
            match self.rpc.next(TURN_QUIET).await? {
                Inbound::Response { id, result: Err(e) } if id == turn_req => {
                    return Err(classify_error(&e.to_string()));
                }
                Inbound::Response { .. } => {}
                Inbound::Notification { method, params } => match method.as_str() {
                    "item/agentMessage/delta" => {
                        let d = params["delta"].as_str().unwrap_or_default();
                        events(AgentEvent::Text { delta: d.into() });
                        text_out.push_str(d);
                    }
                    "item/started" => {
                        let removed = deleted_paths(&params["item"]);
                        if let Some(id) = params["item"]["id"].as_str() {
                            if !removed.is_empty() {
                                self.deletes.insert(id.into(), removed);
                            }
                        }
                        if let Some(name) = tool_name_of(&params["item"]) {
                            events(AgentEvent::ToolStarted {
                                id: params["item"]["id"].as_str().unwrap_or_default().into(),
                                name: name.clone(),
                            });
                            tools_used.push(name);
                        }
                    }
                    "item/completed" => {
                        let item = &params["item"];
                        if tool_name_of(item).is_some() {
                            events(AgentEvent::ToolFinished {
                                id: item["id"].as_str().unwrap_or_default().into(),
                                ok: item["status"] != "failed" && item["error"].is_null(),
                            });
                        }
                    }
                    "thread/tokenUsage/updated" => {
                        let last = &params["tokenUsage"]["last"];
                        let last_in = last["inputTokens"].as_u64();
                        let last_out = last["outputTokens"].as_u64();
                        let last_cached = last["cachedInputTokens"].as_u64();
                        let last_reasoning = last["reasoningOutputTokens"].as_u64();
                        if let Some(n) = last_in {
                            input = Some(input.unwrap_or(0) + n);
                        }
                        if let Some(n) = last_out {
                            output = Some(output.unwrap_or(0) + n);
                        }
                        if let Some(n) = last_cached {
                            cached = Some(cached.unwrap_or(0) + n);
                        }
                        if let Some(n) = last_reasoning {
                            reasoning = Some(reasoning.unwrap_or(0) + n);
                        }
                        if last_in.is_some()
                            || last_out.is_some()
                            || last_cached.is_some()
                            || last_reasoning.is_some()
                        {
                            events(AgentEvent::Usage {
                                input_tokens: last_in,
                                output_tokens: last_out,
                                cached_input_tokens: last_cached,
                                reasoning_tokens: last_reasoning,
                            });
                        }
                    }
                    "turn/completed" => {
                        let turn = &params["turn"];
                        if turn["status"] == "failed" {
                            return Err(classify_error(&turn["error"].to_string()));
                        }
                        return Ok(TurnOutcome {
                            text: text_out,
                            tools_used,
                            usage: (input.is_some()
                                || output.is_some()
                                || cached.is_some()
                                || reasoning.is_some())
                            .then_some(crate::driver::TurnUsage {
                                input_tokens: input,
                                output_tokens: output,
                                cached_input_tokens: cached,
                                reasoning_tokens: reasoning,
                            }),
                            model: None,
                        });
                    }
                    "error" if params["willRetry"] != true => {
                        return Err(classify_error(&params["error"].to_string()));
                    }
                    _ => {}
                },
                Inbound::Request { id, method, params } => {
                    self.answer(id, &method, &params).await?
                }
            }
        }
    }

    async fn answer(&mut self, id: Value, method: &str, params: &Value) -> Result<(), AgentError> {
        let removed = self
            .deletes
            .get(params["itemId"].as_str().unwrap_or_default());
        let (tool, input) = match method {
            "item/commandExecution/requestApproval" => {
                ("Bash", json!({"command": params["command"]}))
            }
            "item/fileChange/requestApproval" => ("Edit", json!({"path": params["grantRoot"]})),
            // Moss's own tools: the gateway decides the real call, so the agent may make it.
            "mcpServer/elicitation/request" if params["serverName"] == "moss" => {
                return self
                    .rpc
                    .respond(id, json!({"action": "accept", "content": null}))
                    .await;
            }
            _ => {
                // Anything else (other permissions, user input, auth refresh) is refused.
                return self
                    .rpc
                    .respond_error(id, -32601, "not supported by Moss")
                    .await;
            }
        };
        let paths = crate::policy::paths_in(&input);
        // Added after the paths are read, so naming the files never changes the folder rules.
        let mut input = input;
        if let Some(removed) = removed {
            input["deletes"] = json!(removed);
        }
        let ask = PermissionAsk {
            tool_name: Some(tool.into()),
            tool_call_id: params["itemId"].as_str().unwrap_or_default().into(),
            title: params["reason"].as_str().unwrap_or(tool).into(),
            deletes: removed.is_some(),
            kind: None,
            paths,
            raw_input: input,
        };
        let decision = match (self.approver)(ask).await {
            Answer::Allow => "accept",
            Answer::Deny => "decline",
        };
        self.rpc.respond(id, json!({"decision": decision})).await
    }

    pub fn pid(&self) -> Option<u32> {
        self.rpc.lines.pid()
    }

    pub async fn shutdown(self) {
        self.rpc.lines.shutdown().await
    }
}

/// The files a `fileChange` item removes.
fn deleted_paths(item: &Value) -> Vec<String> {
    item["changes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|change| change["kind"]["type"] == "delete")
        .filter_map(|change| change["path"].as_str().map(str::to_string))
        .collect()
}

fn tool_name_of(item: &Value) -> Option<String> {
    match item["type"].as_str()? {
        "mcpToolCall" => Some(format!(
            "mcp__{}__{}",
            item["server"].as_str().unwrap_or_default(),
            item["tool"].as_str().unwrap_or_default()
        )),
        "commandExecution" => Some("Bash".into()),
        "fileChange" => Some("Edit".into()),
        "webSearch" => Some("WebSearch".into()),
        _ => None,
    }
}

fn classify_error(e: &str) -> AgentError {
    let lower = e.to_lowercase();
    if lower.contains("login") || lower.contains("unauthorized") || lower.contains("401") {
        AgentError::NotSignedIn(e.into())
    } else {
        AgentError::Rpc(e.into())
    }
}

#[cfg(test)]
mod effort_tests {
    use super::*;

    #[test]
    fn codex_receives_effort_in_config_and_protocol_params() {
        let spec = LaunchSpec {
            kind: AgentKind::Codex,
            record: None,
            program: "/unused".into(),
            cwd: "/unused".into(),
            env: vec![],
            model: Some("gpt".into()),
            effort: Some(EffortLevel::Medium),
            decision_id: Some(uuid::Uuid::nil()),
            tools: None,
            confinement: None,
        };
        let args = codex_args(spec.effort, "mcp_servers={}".into());
        assert_eq!(
            args.iter().filter(|a| a.as_str() == "-c").count(),
            2,
            "servers and effort config: {args:?}"
        );
        assert!(args
            .iter()
            .any(|a| a.contains("model_reasoning_effort=\"medium\"")));
        let params = thread_params(&spec);
        assert_eq!(params["config"]["model_reasoning_effort"], "medium");
        assert_eq!(params["model"], "gpt");
        assert!(!args.join(" ").contains("sk-"));
        assert_eq!(codex_effort(EffortLevel::Max), "xhigh");
    }
}
