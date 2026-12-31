//! Any agent that speaks the Agent Client Protocol (JSON-RPC 2.0 over its standard streams).
//! The launch record gives the start words, so no agent needs code of its own here.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use serde_json::{json, Value};

use crate::driver::*;
use crate::transport::{Inbound, JsonLines, JsonRpc};

const TURN_QUIET: Duration = Duration::from_secs(600);

pub struct AcpSession {
    rpc: JsonRpc,
    approver: Approver,
    session_id: String,
    pub model: String,
    /// The agent's answer to `initialize`: its sign-in methods, abilities and version.
    pub initialize: Value,
    /// What `tool_call` updates have said, keyed by tool call id. A permission ask may carry
    /// only the id.
    announced: HashMap<String, Announced>,
    /// Tool call ids the agent reported as deleting.
    deletes: HashSet<String>,
}

#[derive(Clone, Default)]
struct Announced {
    /// The real tool name. Titles are written by the model and never stand in for it.
    name: Option<String>,
    title: Option<String>,
    kind: Option<String>,
    input: Value,
    paths: Vec<String>,
}

impl Announced {
    /// Folds one update in. A field the update leaves out keeps its last value, and locations
    /// only add up, so a later update cannot hide a file from the check.
    fn take(&mut self, call: &Value) {
        if let Some(name) = real_tool_name(call) {
            self.name = Some(name);
        }
        for (field, key) in [(&mut self.title, "title"), (&mut self.kind, "kind")] {
            if let Some(value) = call[key].as_str() {
                *field = Some(value.into());
            }
        }
        if !call["rawInput"].is_null() {
            self.input = call["rawInput"].clone();
            self.paths.extend(crate::policy::paths_in(&self.input));
        }
        for loc in call["locations"].as_array().into_iter().flatten() {
            if let Some(p) = loc["path"].as_str() {
                self.paths.push(p.into());
            }
        }
        self.paths.sort();
        self.paths.dedup();
    }
}

/// Finds the agent's effort setting among its advertised session config options and returns
/// `(configId, value)`. `None` when the agent does not support effort control.
fn effort_config(created: &Value, effort: EffortLevel) -> Option<(String, String)> {
    let wanted = effort.as_str();
    let option = created["configOptions"].as_array()?.iter().find(|o| {
        o["id"].as_str().is_some_and(|id| {
            let id = id.to_ascii_lowercase();
            id.contains("effort")
                || id.contains("thought")
                || id.contains("think")
                || id.contains("reasoning")
        })
    })?;
    let config_id = option["id"].as_str()?.to_string();
    let value = option["options"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|o| o["value"].as_str())
        .find(|v| v.eq_ignore_ascii_case(wanted))
        .unwrap_or(wanted)
        .to_string();
    Some((config_id, value))
}

impl AcpSession {
    pub async fn start(spec: &LaunchSpec, approver: Approver) -> Result<Self, AgentError> {
        let record = spec
            .record
            .as_ref()
            .ok_or_else(|| AgentError::Launch("the agent has no launch record".into()))?;
        let lines = JsonLines::spawn(spec, &record.args)?;
        let mut rpc = JsonRpc::new(lines);
        let setup = Duration::from_secs(60);
        let initialize = rpc
            .call(
            "initialize",
            json!({
                "protocolVersion": 1,
                // Moss offers no file or terminal access of its own: the agent uses its tools,
                // and each use comes back here as a permission ask.
                "clientCapabilities": {"fs": {"readTextFile": false, "writeTextFile": false}, "terminal": false},
                "clientInfo": {"name": "moss", "version": env!("CARGO_PKG_VERSION")},
            }),
            setup,
        )
        .await?;

        let mcp: Vec<Value> = spec
            .tools
            .iter()
            .map(|t| {
                json!({
                    "name": "moss",
                    "command": t.command,
                    "args": t.args,
                    "env": t.env.iter().map(|(k, v)| json!({"name": k, "value": v})).collect::<Vec<_>>(),
                })
            })
            .collect();
        let created = rpc
            .call(
                "session/new",
                json!({"cwd": spec.cwd, "mcpServers": mcp}),
                setup,
            )
            .await?;
        let session_id = created["sessionId"]
            .as_str()
            .ok_or_else(|| AgentError::Protocol(format!("session/new gave no id: {created}")))?
            .to_string();

        // OpenCode 2 reports the model as a session setting; older agents use `models`.
        let current = created["configOptions"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|o| o["id"] == "model")
            .and_then(|o| o["currentValue"].as_str())
            .or(created["models"]["currentModelId"].as_str())
            .map(str::to_string);
        // With no model named, the agent keeps the person's own default.
        let model = match &spec.model {
            Some(m) if Some(m) != current.as_ref() => {
                let set = rpc
                    .call(
                        "session/set_config_option",
                        json!({"sessionId": session_id, "configId": "model", "value": m}),
                        setup,
                    )
                    .await;
                if set.is_err() {
                    rpc.call(
                        "session/set_model",
                        json!({"sessionId": session_id, "modelId": m}),
                        setup,
                    )
                    .await?;
                }
                m.clone()
            }
            Some(m) => m.clone(),
            None => current.unwrap_or_else(|| "default".into()),
        };
        // Effort is an optional ACP session setting: apply it when the agent offers one, and
        // keep the session's default when the agent does not support it.
        if let Some((config_id, value)) = spec.effort.and_then(|e| effort_config(&created, e)) {
            let set = rpc
                .call(
                    "session/set_config_option",
                    json!({"sessionId": session_id, "configId": config_id, "value": value}),
                    setup,
                )
                .await;
            if set.is_err() {
                eprintln!("moss-acp: agent refused the effort setting; using its default");
            }
        }
        Ok(Self {
            rpc,
            approver,
            session_id,
            model,
            initialize,
            announced: HashMap::new(),
            deletes: HashSet::new(),
        })
    }

    pub async fn prompt(
        &mut self,
        text: &str,
        events: &EventSink,
    ) -> Result<TurnOutcome, AgentError> {
        let req = self
            .rpc
            .start_request(
                "session/prompt",
                json!({"sessionId": self.session_id, "prompt": [{"type": "text", "text": text}]}),
            )
            .await?;
        let mut tools_used = Vec::new();
        let mut text_out = String::new();
        loop {
            match self.rpc.next(TURN_QUIET).await? {
                Inbound::Response { id, result } if id == req => {
                    return match result {
                        Ok(r) if r["stopReason"] == "refusal" => {
                            Err(AgentError::Rpc("the model refused".into()))
                        }
                        Ok(r) => Ok(TurnOutcome {
                            text: text_out,
                            tools_used,
                            usage: prompt_usage(&r),
                            model: None,
                        }),
                        Err(e) => Err(AgentError::Rpc(e.to_string())),
                    };
                }
                Inbound::Response { .. } => {}
                Inbound::Notification { method, params } if method == "session/update" => {
                    let u = &params["update"];
                    if u["kind"] == "delete" {
                        if let Some(id) = u["toolCallId"].as_str() {
                            self.deletes.insert(id.into());
                        }
                    }
                    match u["sessionUpdate"].as_str() {
                        Some("agent_message_chunk") => {
                            if let Some(t) = u["content"]["text"].as_str() {
                                events(AgentEvent::Text { delta: t.into() });
                                text_out.push_str(t);
                            }
                        }
                        Some("tool_call") => {
                            let id = u["toolCallId"].as_str().unwrap_or_default().to_string();
                            let call = announce(&mut self.announced, &id, u);
                            let name = call.name.clone();
                            events(AgentEvent::ToolStarted {
                                id,
                                name: name.clone().unwrap_or_else(|| {
                                    call.title.clone().unwrap_or_else(|| "tool".into())
                                }),
                            });
                            tools_used.extend(name);
                        }
                        Some("tool_call_update") => {
                            if let Some(id) = u["toolCallId"].as_str() {
                                let call = self.announced.entry(id.into()).or_default();
                                let unnamed = call.name.is_none();
                                call.take(u);
                                if unnamed {
                                    tools_used.extend(call.name.clone());
                                }
                            }
                            let status = u["status"].as_str();
                            if matches!(status, Some("completed") | Some("failed")) {
                                // A code-running tool reports the tools it called inside it.
                                for inner in u["rawOutput"]["metadata"]["toolCalls"]
                                    .as_array()
                                    .into_iter()
                                    .flatten()
                                {
                                    if let Some(t) = inner["tool"].as_str() {
                                        tools_used.push(t.replace('.', "_"));
                                    }
                                }
                                events(AgentEvent::ToolFinished {
                                    id: u["toolCallId"].as_str().unwrap_or_default().into(),
                                    ok: status == Some("completed"),
                                });
                            }
                        }
                        _ => {}
                    }
                }
                Inbound::Notification { .. } => {}
                Inbound::Request { id, method, params } => {
                    if method == "session/request_permission" {
                        self.answer_permission(id, &params).await?;
                    } else {
                        self.rpc
                            .respond_error(id, -32601, "not offered by Moss")
                            .await?;
                    }
                }
            }
        }
    }

    async fn answer_permission(&mut self, id: Value, params: &Value) -> Result<(), AgentError> {
        let call = &params["toolCall"];
        let call_id = call["toolCallId"].as_str().unwrap_or_default().to_string();
        let mut seen = recall(&self.announced, &call_id);
        // The ask's own fields are the latest word on the call.
        seen.take(call);
        let deletes = seen.kind.as_deref() == Some("delete") || self.deletes.contains(&call_id);
        let ask = PermissionAsk {
            tool_name: seen.name,
            deletes,
            tool_call_id: call_id,
            title: seen.title.unwrap_or_default(),
            kind: seen.kind,
            raw_input: seen.input,
            paths: seen.paths,
        };
        let options = params["options"].as_array().cloned().unwrap_or_default();
        let outcome = match (self.approver)(ask).await {
            Answer::Allow => match pick_option(&options, true) {
                Some(o) => json!({"outcome": "selected", "optionId": o}),
                None => json!({"outcome": "cancelled"}),
            },
            Answer::Deny => match pick_option(&options, false) {
                Some(o) => json!({"outcome": "selected", "optionId": o}),
                None => json!({"outcome": "cancelled"}),
            },
        };
        self.rpc.respond(id, json!({"outcome": outcome})).await
    }

    pub fn pid(&self) -> Option<u32> {
        self.rpc.lines.pid()
    }

    pub async fn shutdown(self) {
        self.rpc.lines.shutdown().await
    }
}

/// The tool's real name: the protocol's `name` field, then the agent's own metadata, where
/// OpenCode puts it.
fn real_tool_name(call: &Value) -> Option<String> {
    if let Some(n) = call["name"].as_str().filter(|n| !n.is_empty()) {
        return Some(n.into());
    }
    for key in ["toolName", "tool_name", "tool"] {
        if let Some(n) = call["_meta"][key].as_str() {
            return Some(n.into());
        }
        if let Some(n) = call["_meta"]["opencode"][key].as_str() {
            return Some(n.into());
        }
    }
    None
}

/// A new call starts clean, so a reused id cannot inherit an earlier call's name.
fn announce<'a>(
    announced: &'a mut HashMap<String, Announced>,
    id: &str,
    call: &Value,
) -> &'a Announced {
    let entry = announced.entry(id.to_string()).or_default();
    *entry = Announced::default();
    entry.take(call);
    entry
}

/// What was announced for a call. An ask without an id matches nothing.
fn recall(announced: &HashMap<String, Announced>, id: &str) -> Announced {
    match announced.get(id) {
        Some(before) if !id.is_empty() => before.clone(),
        _ => Announced::default(),
    }
}

/// Least privilege: allow once, never a standing grant; reject once on deny.
fn pick_option(options: &[Value], allow: bool) -> Option<String> {
    let wanted: &[&str] = if allow {
        &["allow_once"]
    } else {
        &["reject_once", "reject_always"]
    };
    wanted.iter().find_map(|kind| {
        options
            .iter()
            .find(|o| o["kind"] == *kind)
            .and_then(|o| o["optionId"].as_str().map(str::to_string))
    })
}

/// Token counts from a `session/prompt` response. OpenCode counts cached input and thought
/// tokens apart from `inputTokens` and `outputTokens`.
fn prompt_usage(response: &Value) -> Option<TurnUsage> {
    let count = |name: &str| response["usage"][name].as_u64();
    response["usage"].is_object().then(|| TurnUsage {
        input_tokens: count("inputTokens"),
        output_tokens: count("outputTokens"),
        cached_input_tokens: count("cachedReadTokens"),
        reasoning_tokens: count("thoughtTokens"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_usage_reads_every_token_count_and_stays_empty_without_one() {
        let usage = prompt_usage(&json!({"stopReason": "end_turn", "usage": {
            "inputTokens": 10, "outputTokens": 4, "cachedReadTokens": 6, "thoughtTokens": 2
        }}))
        .unwrap();
        assert_eq!(usage.input_tokens, Some(10));
        assert_eq!(usage.cached_input_tokens, Some(6));
        assert_eq!(usage.reasoning_tokens, Some(2));
        assert_eq!(prompt_usage(&json!({"stopReason": "end_turn"})), None);
    }

    #[test]
    fn allowing_never_picks_a_standing_grant() {
        let always = [
            json!({"optionId": "a", "kind": "allow_always"}),
            json!({"optionId": "r", "kind": "reject_always"}),
        ];
        assert_eq!(pick_option(&always, true), None);
        assert_eq!(pick_option(&always, false), Some("r".into()));
    }

    #[test]
    fn a_call_does_not_inherit_from_an_earlier_one() {
        let mut announced = HashMap::new();
        let named = json!({"_meta": {"toolName": "moss_tasks_list"}});
        announce(&mut announced, "1", &named);
        assert_eq!(announce(&mut announced, "1", &json!({})).name, None);
        announce(&mut announced, "", &named);
        assert_eq!(recall(&announced, "").name, None);
    }
}

#[cfg(test)]
mod effort_tests {
    use super::*;

    #[test]
    fn acp_effort_uses_an_offered_setting_and_skips_when_unsupported() {
        let created = json!({
            "configOptions": [
                {"id": "model", "options": [{"value": "m"}]},
                {"id": "thought_level", "options": [{"value": "Low"}, {"value": "High"}]}
            ]
        });
        assert_eq!(
            effort_config(&created, EffortLevel::High),
            Some(("thought_level".into(), "High".into()))
        );
        assert_eq!(
            effort_config(&json!({"configOptions": []}), EffortLevel::High),
            None
        );
        assert_eq!(effort_config(&json!({}), EffortLevel::Low), None);
    }
}
