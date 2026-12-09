//! Ephemeral agent credentials. The server opens its sealed provider row and sends this over
//! the private runner socket. It is never part of accounts.json or an agent command line.
use serde::Deserialize;

#[derive(Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Credential {
    Subscription { token: String },
    Compatible { key: String, address: String },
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
            (Self::Compatible { key, address }, AgentKind::OpenCode) => {
                // Pass an environment reference in the inline configuration, following
                // legacy acp-launch-credential.ts. The key is a separate environment value.
                let config = serde_json::json!({"provider":{"moss":{"npm":"@ai-sdk/openai-compatible",
                    "name":"Moss", "options":{"baseURL":format!("{}/v1", address.trim_end_matches('/').trim_end_matches("/v1")),
                    "apiKey":"{env:MOSS_AI_KEY}"}, "models":{spec.model.as_deref().unwrap_or_default():{}}}}});
                spec.env.push(("MOSS_AI_KEY".into(), key.clone()));
                spec.env
                    .push(("OPENCODE_CONFIG_CONTENT".into(), config.to_string()));
                spec.env
                    .push(("OPENCODE_DISABLE_MODELS_FETCH".into(), "true".into()));
                if let Some(model) = &mut spec.model {
                    *model = format!("moss/{model}");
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
            Self::Subscription { token } => token,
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
