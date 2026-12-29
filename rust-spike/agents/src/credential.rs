//! Ephemeral agent credentials. The server opens its sealed provider row and sends this over
//! the private runner socket. It is never part of accounts.json or an agent command line.
use serde::Deserialize;

/// OpenCode sends the conversation id that OpenCode Go requires only to providers whose name
/// starts with `opencode`.
const PROVIDER: &str = "opencode-moss";

#[derive(Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Credential {
    Subscription { token: String },
    Compatible { key: String, address: String },
    ClaudeRelay { token: String, address: String },
}

impl Credential {
    pub fn apply(&self, spec: &mut crate::driver::LaunchSpec) -> std::io::Result<()> {
        use crate::driver::AgentKind;
        match (self, spec.kind) {
            (Self::Subscription { token }, AgentKind::Claude) => {
                spec.env
                    .push(("CLAUDE_CODE_OAUTH_TOKEN".into(), token.clone()));
                spec.env.push(("DISABLE_AUTOUPDATER".into(), "1".into()));
            }
            (Self::ClaudeRelay { token, address }, AgentKind::Claude) => {
                // The Anthropic SDK's configured-base bearer path, not the owner's OAuth
                // token. Only this account's scoped relay authorization reaches the agent.
                spec.env
                    .push(("ANTHROPIC_AUTH_TOKEN".into(), token.clone()));
                spec.env
                    .push(("ANTHROPIC_BASE_URL".into(), address.clone()));
                spec.env.push(("DISABLE_AUTOUPDATER".into(), "1".into()));
            }
            (Self::Compatible { key, address }, AgentKind::OpenCode) => {
                // Pass an environment reference in the inline configuration, following
                // legacy acp-launch-credential.ts. The key is a separate environment value.
                let config = serde_json::json!({"provider":{PROVIDER:{"npm":"@ai-sdk/openai-compatible",
                    "name":"Moss", "options":{"baseURL":format!("{}/v1", address.trim_end_matches('/').trim_end_matches("/v1")),
                    "apiKey":"{env:MOSS_AI_KEY}", "setCacheKey":false}, "models":{spec.model.as_deref().unwrap_or_default():{}}}}});
                spec.env.push(("MOSS_AI_KEY".into(), key.clone()));
                spec.env
                    .push(("OPENCODE_CONFIG_CONTENT".into(), config.to_string()));
                spec.env
                    .push(("OPENCODE_DISABLE_MODELS_FETCH".into(), "true".into()));
                if let Some(model) = &mut spec.model {
                    *model = format!("{PROVIDER}/{model}");
                }
            }
            _ => return Err(std::io::Error::other("credential does not match agent")),
        }
        Ok(())
    }
}

impl Drop for Credential {
    fn drop(&mut self) {
        let text = match self {
            Self::Subscription { token } | Self::ClaudeRelay { token, .. } => token,
            Self::Compatible { key, .. } => key,
        };
        // Keep this crate independent of the database/cipher; erase owned bytes on drop.
        unsafe { text.as_bytes_mut().fill(0) };
    }
}

/// Applied before anything an agent says crosses back to the app, including tool arguments.
pub fn scrub(value: &mut serde_json::Value, secret: &str) {
    if secret.is_empty() {
        return;
    }
    match value {
        serde_json::Value::String(text) => *text = text.replace(secret, "[hidden]"),
        serde_json::Value::Array(items) => items.iter_mut().for_each(|v| scrub(v, secret)),
        serde_json::Value::Object(items) => {
            *items = std::mem::take(items)
                .into_iter()
                .map(|(key, mut value)| {
                    scrub(&mut value, secret);
                    (key.replace(secret, "[hidden]"), value)
                })
                .collect();
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn shared_claude_launch_uses_only_the_local_relay_authorization() {
        let credential = super::Credential::ClaudeRelay {
            token: "local-relay-bearer".into(),
            address: "http://127.0.0.1:1".into(),
        };
        let mut spec = crate::driver::LaunchSpec {
            kind: crate::driver::AgentKind::Claude,
            program: "/unused".into(),
            cwd: "/unused".into(),
            env: vec![],
            model: Some("selected-model".into()),
            tools: None,
            confinement: None,
        };
        credential.apply(&mut spec).unwrap();
        assert!(spec
            .env
            .iter()
            .any(|(name, value)| name == "ANTHROPIC_AUTH_TOKEN" && value == "local-relay-bearer"));
        assert!(spec
            .env
            .iter()
            .any(|(name, _)| name == "ANTHROPIC_BASE_URL"));
        assert!(!spec
            .env
            .iter()
            .any(|(name, _)| name == "CLAUDE_CODE_OAUTH_TOKEN" || name == "ANTHROPIC_API_KEY"));
        assert!(!format!("{spec:?}").contains("local-relay-bearer"));
    }

    #[test]
    fn an_echoed_credential_cannot_become_a_reply_or_tool_argument() {
        let mut value =
            serde_json::json!({"text":"opaque-sentinel", "args":[{"key":"opaque-sentinel"}]});
        super::scrub(&mut value, "opaque-sentinel");
        assert!(
            !value.to_string().contains("opaque-sentinel"),
            "credential echo escaped"
        );
        assert!(value.to_string().contains("[hidden]"));
    }
}

#[cfg(test)]
mod provider_tests {
    #[test]
    fn opencode_sends_its_conversation_id_to_our_provider() {
        let credential = super::Credential::Compatible {
            key: "test-key".into(),
            address: "http://127.0.0.1:1".into(),
        };
        let mut spec = crate::driver::LaunchSpec {
            kind: crate::driver::AgentKind::OpenCode,
            program: "/unused".into(),
            cwd: "/unused".into(),
            env: vec![],
            model: Some("selected-model".into()),
            tools: None,
            confinement: None,
        };
        credential.apply(&mut spec).unwrap();

        // OpenCode 1.18.29 keys its session header on this prefix.
        let model = spec.model.as_deref().unwrap();
        let provider = model.strip_suffix("/selected-model").unwrap();
        assert!(provider.starts_with("opencode"));

        let (_, config) = spec
            .env
            .iter()
            .find(|(name, _)| name == "OPENCODE_CONFIG_CONTENT")
            .unwrap();
        let config: serde_json::Value = serde_json::from_str(config).unwrap();
        assert_eq!(
            config["provider"][provider]["options"]["setCacheKey"],
            false
        );
    }
}
